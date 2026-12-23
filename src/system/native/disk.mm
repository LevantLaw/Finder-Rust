#import <Foundation/Foundation.h>

#include <cstdlib>
#include <cstring>
#include <sys/mount.h>

// 用 URLResourceValues 读取卷容量，口径与 macOS「存储空间」一致：
// - volumeTotalCapacity：卷总容量
// - volumeAvailableCapacityForImportantUsage：系统认为重要用途可用的空间（含可清除 purgeable 空间）
// - volumeAvailableCapacityForOpportunisticUsage：机会性可用空间（清理成本更高）
// 返回 JSON 字符串；读取失败时返回 NULL 并填 outError。
extern "C" __attribute__((visibility("default")))
void me_disk_free_string(char *value) {
    free(value);
}

extern "C" __attribute__((visibility("default")))
char *me_disk_capacity(const char *pathUtf8, char **outError) {
    if (outError) *outError = NULL;
    @autoreleasepool {
        if (pathUtf8 == NULL) {
            if (outError) *outError = strdup("路径为空");
            return NULL;
        }
        NSString *path = [NSString stringWithUTF8String:pathUtf8];
        NSURL *url = [NSURL fileURLWithPath:path];
        NSArray *keys = @[
            NSURLVolumeTotalCapacityKey,
            NSURLVolumeAvailableCapacityForImportantUsageKey,
            NSURLVolumeAvailableCapacityForOpportunisticUsageKey,
        ];
        NSError *error = nil;
        NSDictionary<NSURLResourceKey, id> *values = [url resourceValuesForKeys:keys error:&error];
        if (values == nil) {
            if (outError) {
                *outError = strdup((error.localizedDescription ?: @"无法读取卷容量").UTF8String);
            }
            return NULL;
        }
        NSMutableDictionary *payload = [NSMutableDictionary dictionary];
        id total = values[NSURLVolumeTotalCapacityKey];
        if (total != nil) payload[@"total"] = @([total longLongValue]);
        id important = values[NSURLVolumeAvailableCapacityForImportantUsageKey];
        if (important != nil) payload[@"important"] = @([important longLongValue]);
        id opportunistic = values[NSURLVolumeAvailableCapacityForOpportunisticUsageKey];
        if (opportunistic != nil) payload[@"opportunistic"] = @([opportunistic longLongValue]);
        NSData *json = [NSJSONSerialization dataWithJSONObject:payload options:0 error:&error];
        if (json == nil) {
            if (outError) {
                *outError = strdup((error.localizedDescription ?: @"无法生成容量结果").UTF8String);
            }
            return NULL;
        }
        NSString *text = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
        return text ? strdup(text.UTF8String) : NULL;
    }
}


// 进程内枚举当前挂载的卷，替代 fork `/bin/df`。返回 JSON 数组，每项含
// device、mount、total、avail（字节）。
extern "C" __attribute__((visibility("default")))
char *me_disk_mounts(char **outError) {
    if (outError) *outError = NULL;
    @autoreleasepool {
        struct statfs *mounts = NULL;
        int count = getmntinfo(&mounts, MNT_NOWAIT);
        if (mounts == NULL || count <= 0) {
            if (outError) *outError = strdup("无法读取挂载列表");
            return NULL;
        }
        NSMutableArray *list = [NSMutableArray arrayWithCapacity:(NSUInteger)count];
        for (int i = 0; i < count; i++) {
            struct statfs *m = &mounts[i];
            NSString *device = [NSString stringWithUTF8String:m->f_mntfromname];
            NSString *mount = [NSString stringWithUTF8String:m->f_mntonname];
            if (device == nil || mount == nil) continue;
            unsigned long long bsize = (unsigned long long)m->f_bsize;
            [list addObject:@{
                @"device": device,
                @"mount": mount,
                @"total": @((unsigned long long)m->f_blocks * bsize),
                @"avail": @((unsigned long long)m->f_bavail * bsize),
            }];
        }
        NSError *error = nil;
        NSData *json = [NSJSONSerialization dataWithJSONObject:list options:0 error:&error];
        if (json == nil) {
            if (outError) *outError = strdup((error.localizedDescription ?: @"无法生成挂载列表").UTF8String);
            return NULL;
        }
        NSString *text = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
        return text ? strdup(text.UTF8String) : NULL;
    }
}
