#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

#include <cstdlib>
#include <cstring>

static void MESetError(char **outError, NSString *message) {
    if (outError == NULL) return;
    *outError = message ? strdup(message.UTF8String) : NULL;
}

extern "C" __attribute__((visibility("default")))
void me_sandbox_free_string(char *value) {
    free(value);
}

// 在应用沙盒里通过系统打开面板选择目录，并在面板授权仍有效时立即创建安全作用域书签。
extern "C" __attribute__((visibility("default")))
int me_sandbox_pick_folder(char **outPath, char **outBookmark, char **outError) {
    if (outPath) *outPath = NULL;
    if (outBookmark) *outBookmark = NULL;
    if (outError) *outError = NULL;
    __block int result = 0;
    __block NSString *pickedPath = nil;
    __block NSString *pickedBookmark = nil;
    __block NSString *failure = nil;
    void (^pick)(void) = ^{
        @autoreleasepool {
            NSOpenPanel *panel = [NSOpenPanel openPanel];
            panel.canChooseFiles = NO;
            panel.canChooseDirectories = YES;
            panel.canCreateDirectories = YES;
            panel.allowsMultipleSelection = NO;
            panel.resolvesAliases = YES;
            panel.prompt = @"选择";
            panel.message = @"选择允许 Finder-Rust 访问的文件夹";
            [NSApp activateIgnoringOtherApps:YES];
            if ([panel runModal] != NSModalResponseOK) {
                result = 0;
                return;
            }
            NSURL *url = panel.URL;
            if (url == nil || url.path.length == 0) {
                result = -1;
                failure = @"文件夹选择器没有返回路径";
                return;
            }
            NSError *error = nil;
            NSData *data = [url bookmarkDataWithOptions:NSURLBookmarkCreationWithSecurityScope
                         includingResourceValuesForKeys:nil
                                          relativeToURL:nil
                                                  error:&error];
            if (data == nil) {
                result = -1;
                failure = error.localizedDescription ?: @"无法创建安全作用域书签";
                return;
            }
            pickedPath = url.path;
            pickedBookmark = [data base64EncodedStringWithOptions:0];
            result = 1;
        }
    };
    if ([NSThread isMainThread]) {
        pick();
    } else {
        dispatch_sync(dispatch_get_main_queue(), pick);
    }
    if (result == 1) {
        if (outPath) *outPath = strdup(pickedPath.UTF8String);
        if (outBookmark) *outBookmark = strdup(pickedBookmark.UTF8String);
    } else if (result < 0) {
        MESetError(outError, failure ?: @"无法打开文件夹选择器");
    }
    return result;
}

extern "C" __attribute__((visibility("default")))
char *me_sandbox_bookmark_create(const char *pathUtf8, bool explicitScope, char **outError) {
    if (outError) *outError = NULL;
    @autoreleasepool {
        if (pathUtf8 == NULL) {
            MESetError(outError, @"路径为空");
            return NULL;
        }
        NSString *path = [NSString stringWithUTF8String:pathUtf8];
        NSURL *url = [NSURL fileURLWithPath:path];
        NSError *error = nil;
        NSURLBookmarkCreationOptions options = explicitScope
            ? NSURLBookmarkCreationWithSecurityScope : 0;
        NSData *data = [url bookmarkDataWithOptions:options
                     includingResourceValuesForKeys:nil
                                      relativeToURL:nil
                                              error:&error];
        if (data == nil) {
            MESetError(outError, error.localizedDescription ?: @"无法创建书签");
            return NULL;
        }
        return strdup([data base64EncodedStringWithOptions:0].UTF8String);
    }
}

extern "C" __attribute__((visibility("default")))
void *me_sandbox_bookmark_open(const char *bookmarkUtf8, char **outPath, char **outRefreshed,
                       bool *outStale, char **outError) {
    if (outPath) *outPath = NULL;
    if (outRefreshed) *outRefreshed = NULL;
    if (outStale) *outStale = false;
    if (outError) *outError = NULL;
    @autoreleasepool {
        if (bookmarkUtf8 == NULL) {
            MESetError(outError, @"书签为空");
            return NULL;
        }
        NSString *encoded = [NSString stringWithUTF8String:bookmarkUtf8];
        NSData *data = [[NSData alloc] initWithBase64EncodedString:encoded options:0];
        if (data == nil) {
            MESetError(outError, @"书签格式无效");
            return NULL;
        }
        BOOL stale = NO;
        NSError *error = nil;
        NSURL *url = [NSURL URLByResolvingBookmarkData:data
                                              options:NSURLBookmarkResolutionWithSecurityScope |
                                                      NSURLBookmarkResolutionWithoutUI
                                        relativeToURL:nil
                                  bookmarkDataIsStale:&stale
                                                error:&error];
        if (url == nil) {
            MESetError(outError, error.localizedDescription ?: @"无法解析书签");
            return NULL;
        }
        if (![url startAccessingSecurityScopedResource]) {
            MESetError(outError, @"无法启用安全作用域访问");
            return NULL;
        }
        if (outStale) *outStale = stale;
        if (outPath) *outPath = strdup(url.path.UTF8String);
        if (stale && outRefreshed) {
            NSError *refreshError = nil;
            NSData *refreshed = [url bookmarkDataWithOptions:NSURLBookmarkCreationWithSecurityScope
                                 includingResourceValuesForKeys:nil
                                                  relativeToURL:nil
                                                          error:&refreshError];
            if (refreshed != nil) {
                *outRefreshed = strdup([refreshed base64EncodedStringWithOptions:0].UTF8String);
            }
        }
        return (__bridge_retained void *)url;
    }
}

extern "C" __attribute__((visibility("default")))
void me_sandbox_bookmark_close(void *scope) {
    if (scope == NULL) return;
    @autoreleasepool {
        NSURL *url = (__bridge_transfer NSURL *)scope;
        [url stopAccessingSecurityScopedResource];
    }
}
