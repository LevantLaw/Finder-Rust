#import <AppKit/AppKit.h>
#import <CoreServices/CoreServices.h>
#import <Foundation/Foundation.h>

#include <cstdlib>
#include <cstring>

static void MESetError(char **outError, NSString *message) {
    if (outError == NULL) return;
    *outError = message ? strdup(message.UTF8String) : NULL;
}

extern "C" __attribute__((visibility("default")))
void me_free_string(char *value) {
    free(value);
}

// ---------- 默认文件管理器（LaunchServices 角色处理程序） ----------

static const char *kAppBundleId = "top.finder-rust";
static const char *kFinderBundleId = "com.apple.finder";
static NSString *kFolderUti = @"public.folder";
static NSString *kDirectoryUti = @"public.directory";

// 通过 LaunchServices 官方接口读写默认处理程序，设置后立即生效，无需注销或重启。
static NSString *MEEffectiveHandler(NSString *uti) {
    CFStringRef result = LSCopyDefaultRoleHandlerForContentType(
        (__bridge CFStringRef)uti, kLSRolesAll);
    if (result == NULL) return nil;
    return CFBridgingRelease(result);
}

static BOOL MESetHandler(NSString *uti, NSString *bundleId) {
    return LSSetDefaultRoleHandlerForContentType(
        (__bridge CFStringRef)uti, kLSRolesAll,
        (__bridge CFStringRef)bundleId) == noErr;
}

static NSString *MEReadFileViewer(NSError **outError) {
    if (!CFPreferencesSynchronize(kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)) {
        if (outError) {
            *outError = [NSError errorWithDomain:@"FinderRust" code:2
                userInfo:@{NSLocalizedDescriptionKey: @"默认文件查看器设置同步失败。"}];
        }
        return nil;
    }
    CFPropertyListRef value = CFPreferencesCopyValue(
        CFSTR("NSFileViewer"), kCFPreferencesAnyApplication,
        kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    if (value == NULL) return nil;
    id object = CFBridgingRelease(value);
    if (![object isKindOfClass:[NSString class]]) {
        if (outError) {
            *outError = [NSError errorWithDomain:@"FinderRust" code:3
                userInfo:@{NSLocalizedDescriptionKey: @"NSFileViewer 设置格式异常，请先移除该系统偏好后重试。"}];
        }
        return nil;
    }
    return (NSString *)object;
}

static BOOL MEWriteFileViewer(NSString *bundleId) {
    CFPreferencesSetValue(CFSTR("NSFileViewer"),
        bundleId == nil ? NULL : (__bridge CFPropertyListRef)bundleId,
        kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    return CFPreferencesSynchronize(kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
}

// isDefault/partial: -1 未知，0 否，1 是；返回 1 成功读取，0 读取失败。
extern "C" __attribute__((visibility("default")))
int me_folder_handler_status(int *outIsDefault, int *outPartial) {
    @autoreleasepool {
        if (outIsDefault) *outIsDefault = -1;
        if (outPartial) *outPartial = 0;
        NSString *folder = MEEffectiveHandler(kFolderUti);
        NSString *directory = MEEffectiveHandler(kDirectoryUti);
        NSError *viewerError = nil;
        NSString *viewer = MEReadFileViewer(&viewerError);
        if (viewerError != nil) return 0;
        NSString *ours = @(kAppBundleId);
        BOOL folderIsOurs = [folder.lowercaseString isEqualToString:ours];
        BOOL directoryIsOurs = [directory.lowercaseString isEqualToString:ours];
        BOOL viewerIsOurs = [viewer.lowercaseString isEqualToString:ours];
        BOOL allOurs = folderIsOurs && directoryIsOurs && viewerIsOurs;
        if (outIsDefault) *outIsDefault = allOurs ? 1 : 0;
        if (outPartial) *outPartial = (!allOurs && (folderIsOurs || directoryIsOurs || viewerIsOurs)) ? 1 : 0;
        return 1;
    }
}

extern "C" __attribute__((visibility("default")))
int me_set_folder_handler(int ours, char **outMessage) {
    if (outMessage) *outMessage = NULL;
    @autoreleasepool {
        NSString *target = ours ? @(kAppBundleId) : @(kFinderBundleId);
        NSString *previousFolder = MEEffectiveHandler(kFolderUti) ?: @(kFinderBundleId);
        NSString *previousDirectory = MEEffectiveHandler(kDirectoryUti) ?: @(kFinderBundleId);
        NSString *previousViewer = MEReadFileViewer(NULL);
        BOOL written = MESetHandler(kFolderUti, target) &&
                       MESetHandler(kDirectoryUti, target) &&
                       MEWriteFileViewer(target);
        NSString *folder = MEEffectiveHandler(kFolderUti);
        NSString *directory = MEEffectiveHandler(kDirectoryUti);
        NSString *viewer = MEReadFileViewer(NULL);
        BOOL ok = written &&
                  [folder.lowercaseString isEqualToString:target.lowercaseString] &&
                  [directory.lowercaseString isEqualToString:target.lowercaseString] &&
                  [viewer.lowercaseString isEqualToString:target.lowercaseString];
        if (!ok) {
            MESetHandler(kFolderUti, previousFolder);
            MESetHandler(kDirectoryUti, previousDirectory);
            MEWriteFileViewer(previousViewer);
            MESetError(outMessage, @"系统未保存完整的默认查看器设置。");
            return 0;
        }
        MESetError(outMessage, ours
            ? @"已接管“在 Finder 中打开”请求。"
            : @"已恢复 Finder 为默认处理程序。");
        return 1;
    }
}
