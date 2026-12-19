#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

typedef void (*MEDragCallback)(void* context, int phase, double x, double y, int operation);
extern "C" void me_drag_ended_callback(void* context, int phase, double x, double y, int operation);

@interface MEDragSource : NSObject <NSDraggingSource>
@property(nonatomic) NSDragOperation operationMask;
@property(nonatomic) void* callbackContext;
@property(nonatomic) MEDragCallback callback;
@end

static NSMutableSet<MEDragSource*>* MEDragActiveSources(void) {
    static NSMutableSet<MEDragSource*>* sources = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        sources = [NSMutableSet set];
    });
    return sources;
}

@implementation MEDragSource
- (NSDragOperation)draggingSession:(NSDraggingSession*)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return self.operationMask;
}
- (BOOL)ignoreModifierKeysForDraggingSession:(NSDraggingSession*)session {
    return NO;
}
- (void)draggingSession:(NSDraggingSession*)session
           endedAtPoint:(NSPoint)screenPoint
              operation:(NSDragOperation)operation {
    if (self.callback) {
        self.callback(self.callbackContext, 2, screenPoint.x, screenPoint.y, (int)operation);
    }
    [MEDragActiveSources() removeObject:self];
}
@end

static NSArray<NSString*>* MEDragParsePaths(const char* bytes, int byteLength) {
    if (bytes == NULL || byteLength <= 0) return @[];
    NSMutableArray<NSString*>* paths = [NSMutableArray array];
    const char* segmentStart = bytes;
    int segmentLength = 0;
    for (int i = 0; i < byteLength; ++i) {
        if (bytes[i] == '\0') {
            if (segmentLength > 0) {
                NSString* path = [[NSString alloc] initWithBytes:segmentStart
                                                          length:(NSUInteger)segmentLength
                                                        encoding:NSUTF8StringEncoding];
                if (path.length > 0) [paths addObject:path];
            }
            segmentStart = bytes + i + 1;
            segmentLength = 0;
        } else {
            ++segmentLength;
        }
    }
    return paths;
}

// 在 webview/窗口视图上启动系统文件拖拽会话；路径用 NUL 分隔。
extern "C" __attribute__((visibility("default")))
int me_begin_file_drag(void* nsViewHandle, double x, double y,
    const char* pathsUtf8, int pathsByteLength, int operationMask) {
    @autoreleasepool {
        if (nsViewHandle == NULL) return 0;
        NSView* view = (__bridge NSView*)nsViewHandle;
        NSArray<NSString*>* paths = MEDragParsePaths(pathsUtf8, pathsByteLength);
        if (paths.count == 0) return 0;

        NSPoint point = NSMakePoint(x, y);
        if (!view.isFlipped) point.y = view.bounds.size.height - y;

        NSEvent* event = [NSApp currentEvent];
        NSEventType eventType = event.type;
        BOOL isMouseEvent = (eventType >= NSEventTypeLeftMouseDown && eventType <= NSEventTypeMouseExited)
            || (eventType >= NSEventTypeOtherMouseDown && eventType <= NSEventTypeOtherMouseDragged);
        if (!isMouseEvent) {
            NSWindow* window = view.window;
            if (window == nil) return 0;
            NSPoint inWindow = [view convertPoint:point toView:nil];
            NSRect screenRect = [window convertRectToScreen:NSMakeRect(inWindow.x, inWindow.y, 0.0, 0.0)];
            CGEventRef cgEvent = CGEventCreateMouseEvent(NULL, kCGEventLeftMouseDown,
                NSPointToCGPoint(screenRect.origin), kCGMouseButtonLeft);
            event = [NSEvent eventWithCGEvent:cgEvent];
            CFRelease(cgEvent);
        }
        if (event == nil) return 0;

        NSImage* icon = [NSWorkspace.sharedWorkspace iconForFile:paths.firstObject];
        if (icon == nil) icon = [[NSImage alloc] initWithSize:NSMakeSize(48, 48)];
        NSImage* preview = [icon copy];
        preview.size = NSMakeSize(48, 48);

        NSMutableArray<NSDraggingItem*>* draggingItems = [NSMutableArray arrayWithCapacity:paths.count];
        for (NSUInteger index = 0; index < paths.count; ++index) {
            NSString* path = paths[index];
            BOOL isDirectory = NO;
            [[NSFileManager defaultManager] fileExistsAtPath:path isDirectory:&isDirectory];
            NSURL* fileUrl = [NSURL fileURLWithPath:path isDirectory:isDirectory];
            NSDraggingItem* item = [[NSDraggingItem alloc] initWithPasteboardWriter:fileUrl];
            CGFloat offset = MIN(index, 3) * 4.0;
            NSRect frame = NSMakeRect(point.x + offset, point.y - offset, 48.0, 48.0);
            [item setDraggingFrame:frame contents:preview];
            [draggingItems addObject:item];
        }

        MEDragSource* source = [MEDragSource new];
        source.operationMask = (NSDragOperation)operationMask;
        source.callback = me_drag_ended_callback;
        [MEDragActiveSources() addObject:source];
        [view beginDraggingSessionWithItems:draggingItems event:event source:source];
        return 1;
    }
}
