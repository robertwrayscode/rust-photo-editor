// Thin iPhone shell around the Rust photo editor.
//
// main() hands control to Rust (eframe/winit run the app), and the two C functions
// below give Rust access to the camera, the system photo picker and the Share sheet.

#import <UIKit/UIKit.h>
#import <PhotosUI/PhotosUI.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

// Implemented in Rust (src/platform.rs).
extern void photo_editor_start(void);
extern void photo_editor_receive_file(const char *name, const uint8_t *bytes, size_t len, bool as_layer);

static UIViewController *PETopViewController(void) {
    UIWindow *window = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *w in ((UIWindowScene *)scene).windows) {
            if (w.isKeyWindow) { window = w; break; }
        }
        if (!window) window = ((UIWindowScene *)scene).windows.firstObject;
        if (window) break;
    }
    UIViewController *vc = window.rootViewController;
    while (vc.presentedViewController) vc = vc.presentedViewController;
    return vc;
}

/// Turn any photo (HEIC, sideways JPEG, …) into upright JPEG or PNG bytes Rust can read.
static NSData *PEUprightImageData(NSData *data, NSString **extension) {
    const uint8_t *b = data.bytes;
    BOOL isPNG = data.length > 8 && b[0] == 0x89 && b[1] == 'P' && b[2] == 'N' && b[3] == 'G';
    if (isPNG) { *extension = @"png"; return data; } // keeps transparency
    UIImage *image = [UIImage imageWithData:data];
    if (!image) return nil;
    if (image.imageOrientation != UIImageOrientationUp) {
        UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat preferredFormat];
        format.scale = image.scale;
        UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc] initWithSize:image.size format:format];
        image = [renderer imageWithActions:^(UIGraphicsImageRendererContext *ctx) {
            [image drawInRect:CGRectMake(0, 0, image.size.width, image.size.height)];
        }];
    }
    *extension = @"jpg";
    return UIImageJPEGRepresentation(image, 0.95);
}

@interface PEPickerDelegate : NSObject <PHPickerViewControllerDelegate>
@end

@implementation PEPickerDelegate
- (void)picker:(PHPickerViewController *)picker didFinishPicking:(NSArray<PHPickerResult *> *)results {
    [picker dismissViewControllerAnimated:YES completion:nil];
    for (PHPickerResult *result in results) {
        NSItemProvider *provider = result.itemProvider;
        NSString *baseName = provider.suggestedName.length ? provider.suggestedName : @"Photo";
        [provider loadDataRepresentationForTypeIdentifier:UTTypeImage.identifier
                                        completionHandler:^(NSData *data, NSError *error) {
            if (!data) return;
            NSString *extension = @"jpg";
            NSData *upright = PEUprightImageData(data, &extension);
            if (!upright) return;
            NSString *name = [NSString stringWithFormat:@"%@.%@", baseName, extension];
            dispatch_async(dispatch_get_main_queue(), ^{
                photo_editor_receive_file(name.UTF8String, upright.bytes, upright.length, false);
            });
        }];
    }
}
@end

static PEPickerDelegate *gPickerDelegate;

/// Show the Photos picker; `limit` > 1 lets the user choose several (for collages).
void ios_pick_images(int32_t limit) {
    dispatch_async(dispatch_get_main_queue(), ^{
        PHPickerConfiguration *config = [[PHPickerConfiguration alloc] init];
        config.filter = [PHPickerFilter imagesFilter];
        config.selectionLimit = limit;
        config.preferredAssetRepresentationMode = PHPickerConfigurationAssetRepresentationModeCurrent;
        PHPickerViewController *picker = [[PHPickerViewController alloc] initWithConfiguration:config];
        if (!gPickerDelegate) gPickerDelegate = [[PEPickerDelegate alloc] init];
        picker.delegate = gPickerDelegate;
        [PETopViewController() presentViewController:picker animated:YES completion:nil];
    });
}

// ---- Camera

@interface PECameraDelegate : NSObject <UIImagePickerControllerDelegate, UINavigationControllerDelegate>
@end

@implementation PECameraDelegate
- (void)imagePickerController:(UIImagePickerController *)picker didFinishPickingMediaWithInfo:(NSDictionary<UIImagePickerControllerInfoKey, id> *)info {
    [picker dismissViewControllerAnimated:YES completion:nil];
    UIImage *image = info[UIImagePickerControllerOriginalImage];
    if (!image) return;
    NSData *jpeg = UIImageJPEGRepresentation(image, 0.95);
    NSString *extension = @"jpg";
    NSData *upright = PEUprightImageData(jpeg, &extension);
    if (!upright) return;
    photo_editor_receive_file("Camera.jpg", upright.bytes, upright.length, false);
}
- (void)imagePickerControllerDidCancel:(UIImagePickerController *)picker {
    [picker dismissViewControllerAnimated:YES completion:nil];
}
@end

static PECameraDelegate *gCameraDelegate;

/// Open the camera (falls back to the Photos picker where there is none, e.g. the simulator).
void ios_take_photo(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![UIImagePickerController isSourceTypeAvailable:UIImagePickerControllerSourceTypeCamera]) {
            ios_pick_images(1);
            return;
        }
        UIImagePickerController *camera = [[UIImagePickerController alloc] init];
        camera.sourceType = UIImagePickerControllerSourceTypeCamera;
        if (!gCameraDelegate) gCameraDelegate = [[PECameraDelegate alloc] init];
        camera.delegate = gCameraDelegate;
        [PETopViewController() presentViewController:camera animated:YES completion:nil];
    });
}

void ios_share_file(const char *name, const uint8_t *bytes, size_t len) {
    NSData *data = [NSData dataWithBytes:bytes length:len];
    NSString *fileName = [NSString stringWithUTF8String:name];
    dispatch_async(dispatch_get_main_queue(), ^{
        NSURL *url = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:fileName]];
        [data writeToURL:url atomically:YES];
        UIActivityViewController *share = [[UIActivityViewController alloc] initWithActivityItems:@[url]
                                                                            applicationActivities:nil];
        UIViewController *top = PETopViewController();
        // iPad shows the Share sheet as a popover, which needs an anchor.
        share.popoverPresentationController.sourceView = top.view;
        share.popoverPresentationController.sourceRect =
            CGRectMake(CGRectGetMidX(top.view.bounds), CGRectGetMidY(top.view.bounds), 1, 1);
        share.popoverPresentationController.permittedArrowDirections = 0;
        [top presentViewController:share animated:YES completion:nil];
    });
}

int main(int argc, char *argv[]) {
    @autoreleasepool {
        photo_editor_start(); // never returns: winit runs UIApplicationMain
    }
    return 0;
}
