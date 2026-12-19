#import <Foundation/Foundation.h>
#import <Vision/Vision.h>

#include <cstdlib>
#include <cstring>

static void MESetVisionError(char **outError, NSString *message) {
    if (outError == NULL) return;
    *outError = message ? strdup(message.UTF8String) : NULL;
}

extern "C" __attribute__((visibility("default")))
void me_vision_free_string(char *value) {
    free(value);
}

// 使用 macOS 自带 Vision 对图片做场景分类、OCR 与人脸框检测；返回 JSON 字符串。
extern "C" __attribute__((visibility("default")))
char *me_vision_analyze(const char *pathUtf8, char **outError) {
    if (outError) *outError = NULL;
    @autoreleasepool {
        if (pathUtf8 == NULL) {
            MESetVisionError(outError, @"图片路径为空");
            return NULL;
        }
        NSString *path = [NSString stringWithUTF8String:pathUtf8];
        NSURL *url = [NSURL fileURLWithPath:path];
        if (![[NSFileManager defaultManager] fileExistsAtPath:path]) {
            MESetVisionError(outError, @"图片文件不存在");
            return NULL;
        }

        VNClassifyImageRequest *classify = [[VNClassifyImageRequest alloc] init];
        VNRecognizeTextRequest *recognize = [[VNRecognizeTextRequest alloc] init];
        recognize.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        recognize.usesLanguageCorrection = YES;
        recognize.recognitionLanguages = @[@"zh-Hans", @"zh-Hant", @"en"];
        VNDetectFaceRectanglesRequest *faceRequest = [[VNDetectFaceRectanglesRequest alloc] init];

        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithURL:url options:@{}];
        NSError *error = nil;
        if (![handler performRequests:@[classify, recognize, faceRequest] error:&error]) {
            MESetVisionError(outError, error.localizedDescription ?: @"Vision 分析失败");
            return NULL;
        }

        NSMutableArray *classifications = [NSMutableArray array];
        for (VNClassificationObservation *observation in classify.results) {
            if (observation.confidence < 0.3) continue;
            [classifications addObject:@{
                @"identifier": observation.identifier ?: @"",
                @"confidence": @(observation.confidence),
            }];
        }

        NSMutableArray *texts = [NSMutableArray array];
        for (VNRecognizedTextObservation *observation in recognize.results) {
            VNRecognizedText *candidate = [[observation topCandidates:1] firstObject];
            if (candidate == nil || candidate.string.length == 0) continue;
            [texts addObject:@{
                @"text": candidate.string,
                @"confidence": @(candidate.confidence),
            }];
        }

        NSMutableArray *faces = [NSMutableArray array];
        for (VNFaceObservation *face in faceRequest.results) {
            NSString *featurePrint = nil;
            VNGenerateImageFeaturePrintRequest *printRequest = [[VNGenerateImageFeaturePrintRequest alloc] init];
            printRequest.regionOfInterest = face.boundingBox;
            VNImageRequestHandler *printHandler = [[VNImageRequestHandler alloc] initWithURL:url options:@{}];
            NSError *printError = nil;
            if ([printHandler performRequests:@[printRequest] error:&printError]) {
                VNFeaturePrintObservation *observation = [printRequest.results firstObject];
                if (observation.data != nil) {
                    featurePrint = [observation.data base64EncodedStringWithOptions:0];
                }
            }
            NSMutableDictionary *item = [NSMutableDictionary dictionary];
            item[@"x"] = @(face.boundingBox.origin.x);
            item[@"y"] = @(face.boundingBox.origin.y);
            item[@"width"] = @(face.boundingBox.size.width);
            item[@"height"] = @(face.boundingBox.size.height);
            if (featurePrint != nil) item[@"featurePrint"] = featurePrint;
            [faces addObject:item];
        }

        NSDictionary *payload = @{
            @"classifications": classifications,
            @"texts": texts,
            @"faces": faces,
        };
        NSData *json = [NSJSONSerialization dataWithJSONObject:payload options:0 error:&error];
        if (json == nil) {
            MESetVisionError(outError, error.localizedDescription ?: @"无法生成分析结果");
            return NULL;
        }
        NSString *text = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
        return text ? strdup(text.UTF8String) : NULL;
    }
}
