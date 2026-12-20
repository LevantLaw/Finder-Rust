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

// ---------- 默认文件管理器（LaunchServices 偏好） ----------

static const char *kAppBundleId = "top.finder-rust";
static const char *kFinderBundleId = "com.apple.finder";
static NSString *kFolderUti = @"public.folder";
static NSString *kLaunchServicesDomain = @"com.apple.LaunchServices/com.apple.launchservices.secure";

static NSArray *MEReadFolderHandlers(NSError **outError) {
    CFPropertyListRef value = CFPreferencesCopyValue(
        CFSTR("LSHandlers"), (__bridge CFStringRef)kLaunchServicesDomain,
        kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    if (value == NULL) return @[];
    NSArray *handlers = CFBridgingRelease(value);
    if (![handlers isKindOfClass:[NSArray class]]) {
        if (outError) {
            *outError = [NSError errorWithDomain:@"FinderRust" code:1
                userInfo:@{NSLocalizedDescriptionKey: @"LSHandlers 配置格式异常，未修改已有配置。"}];
        }
        return nil;
    }
    return handlers;
}

static NSString *MESavedFolderHandler(NSArray *handlers) {
    NSString *found = nil;
    for (id entry in handlers) {
        if (![entry isKindOfClass:[NSDictionary class]]) continue;
        NSDictionary *dict = (NSDictionary *)entry;
        if (![dict[@"LSHandlerContentType"] isEqual:kFolderUti]) continue;
        NSString *value = dict[@"LSHandlerRoleAll"] ?: dict[@"LSHandlerRoleViewer"];
        if ([value isKindOfClass:[NSString class]] && value.length > 0) found = value;
    }
    return found;
}

static NSString *MEEffectiveFolderHandler(void) {
    CFStringRef result = LSCopyDefaultRoleHandlerForContentType(CFSTR("public.folder"), kLSRolesAll);
    if (result == NULL) return nil;
    return CFBridgingRelease(result);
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

static BOOL MEWriteFolderHandler(NSString *bundleId) {
    NSArray *handlers = MEReadFolderHandlers(NULL);
    if (handlers == nil) return NO;
    NSMutableArray *updated = [NSMutableArray array];
    for (id entry in handlers) {
        if ([entry isKindOfClass:[NSDictionary class]] &&
            [((NSDictionary *)entry)[@"LSHandlerContentType"] isEqual:kFolderUti]) {
            continue;
        }
        [updated addObject:entry];
    }
    [updated addObject:@{
        @"LSHandlerContentType": kFolderUti,
        @"LSHandlerPreferredVersions": @{@"LSHandlerRoleAll": @"-"},
        @"LSHandlerRoleAll": bundleId,
    }];
    CFPreferencesSetValue(CFSTR("LSHandlers"), (__bridge CFPropertyListRef)updated,
        (__bridge CFStringRef)kLaunchServicesDomain,
        kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    return CFPreferencesSynchronize((__bridge CFStringRef)kLaunchServicesDomain,
        kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
}

// isDefault/requiresRestart: -1 未知，0 否，1 是；返回 1 成功读取，0 读取失败。
extern "C" __attribute__((visibility("default")))
int me_folder_handler_status(int *outIsDefault, int *outRequiresRestart, int *outPartial) {
    @autoreleasepool {
        if (outIsDefault) *outIsDefault = -1;
        if (outRequiresRestart) *outRequiresRestart = -1;
        if (outPartial) *outPartial = 0;
        NSError *error = nil;
        NSArray *handlers = MEReadFolderHandlers(&error);
        if (handlers == nil) return 0;
        NSString *saved = MESavedFolderHandler(handlers);
        NSString *effective = MEEffectiveFolderHandler();
        NSString *active = saved ?: effective;
        NSString *viewer = nil;
        NSError *viewerError = nil;
        viewer = MEReadFileViewer(&viewerError);
        if (viewerError != nil) return 0;
        BOOL folderIsOurs = [active.lowercaseString isEqualToString:@(kAppBundleId)];
        BOOL viewerIsOurs = [viewer.lowercaseString isEqualToString:@(kAppBundleId)];
        if (outIsDefault) *outIsDefault = (folderIsOurs && viewerIsOurs) ? 1 : 0;
        if (outRequiresRestart) {
            if (effective == nil || saved == nil) *outRequiresRestart = -1;
            else *outRequiresRestart = [effective.lowercaseString isEqualToString:saved.lowercaseString] ? 0 : 1;
        }
        if (outPartial) *outPartial = (folderIsOurs != viewerIsOurs) ? 1 : 0;
        return 1;
    }
}

extern "C" __attribute__((visibility("default")))
int me_set_folder_handler(int ours, char **outMessage) {
    if (outMessage) *outMessage = NULL;
    @autoreleasepool {
        NSString *target = ours ? @(kAppBundleId) : @(kFinderBundleId);
        NSError *error = nil;
        NSArray *handlers = MEReadFolderHandlers(&error);
        if (handlers == nil) {
            MESetError(outMessage, error.localizedDescription);
            return 0;
        }
        NSString *previousFolder = MESavedFolderHandler(handlers) ?: MEEffectiveFolderHandler() ?: @(kFinderBundleId);
        NSString *previousViewer = MEReadFileViewer(NULL);
        NSString *nextViewer = ours ? @(kAppBundleId) : @(kFinderBundleId);
        if (!MEWriteFolderHandler(target) || !MEWriteFileViewer(nextViewer)) {
            MEWriteFolderHandler(previousFolder);
            MEWriteFileViewer(previousViewer);
            MESetError(outMessage, @"系统未保存完整的默认查看器设置。");
            return 0;
        }
        NSArray *checkHandlers = MEReadFolderHandlers(NULL);
        NSString *saved = MESavedFolderHandler(checkHandlers);
        NSString *viewer = MEReadFileViewer(NULL);
        BOOL ok = [saved.lowercaseString isEqualToString:target.lowercaseString] &&
                  (nextViewer == nil ? viewer == nil
                                     : [viewer.lowercaseString isEqualToString:nextViewer.lowercaseString]);
        if (!ok) {
            MEWriteFolderHandler(previousFolder);
            MEWriteFileViewer(previousViewer);
            MESetError(outMessage, @"系统未保存完整的默认查看器设置。");
            return 0;
        }
        MESetError(outMessage, ours
            ? @"已接管“在 Finder 中打开”请求。请重启电脑，使更改生效。"
            : @"已恢复 Finder 为默认处理程序。请重启电脑，使更改生效。");
        return 1;
    }
}

