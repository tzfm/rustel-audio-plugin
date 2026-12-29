// Exercise the AppKit editor offscreen without a running Max or Live.
#import "panel.m"
#include <assert.h>
#include <stdio.h>

@interface HiddenPanel : RustelWindow
@property NSWindow *host;
@end

@implementation HiddenPanel
- (NSWindow *)parentWindow { return self.host; }
- (void)orderWindow:(NSWindowOrderingMode)place relativeTo:(NSInteger)number {
    assert(place == NSWindowOut);
    [super orderWindow:place relativeTo:number];
}
@end

static void resize(HiddenPanel *panel, CGFloat width, CGFloat height) {
    [panel.host setFrame:NSMakeRect(0, 0, width + 18, 900) display:NO];
    panel.preferredHeight = height;
    panel.bottomInset = 215;
    [panel layoutPanel];
    [panel.contentView layoutSubtreeIfNeeded];
    assert(!panel.host.isVisible && !panel.isVisible);
    assert(NSEqualRects(panel.frame, NSMakeRect(9, 215, width, height)));
    assert(NSWidth(panel.score.enclosingScrollView.frame) == width);
    assert(NSHeight(panel.score.enclosingScrollView.frame) == height - 38);
    assert(panel.status.hidden || NSMaxX(panel.status.frame) <= NSMinX(panel.position.frame));
}

static NSMutableArray *messages;
static void receive(void *owner, const char *name, long slot, const char *text) {
    [messages addObject:@[@(name), @(slot), text ? @(text) : @""]];
}

static void check_editor(double *rgb) {
    HiddenPanel *panel = [[HiddenPanel alloc] initWithPalette:rgb];
    panel.host = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,1080,900)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:YES];
    resize(panel, 1060, 180);
    NSMutableString *code = NSMutableString.string;
    for (int i = 0; i < 60; ++i)
        [code appendString:@"// é 🌙 夜\nnote(\"eb4\")\n"];
    NSRange token = [code rangeOfString:@"eb4" options:NSBackwardsSearch];
    report r = {.running = 1, .previewing = 1, .tempo = 120, .count = 2};
    r.ranges[0] = (int)[[code substringToIndex:token.location] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    r.ranges[1] = r.ranges[0] + 3;
    [panel loadSource:code slot:16 caret:token.location];
    [panel update:&r slot:16];
    NSTextView *score = panel.score;
    NSRange span;
    assert([score.layoutManager temporaryAttribute:NSBackgroundColorAttributeName
            atCharacterIndex:token.location effectiveRange:&span]);
    assert(NSEqualRanges(span, token) && score.selectedRange.location == token.location);
    assert(NSMinY(score.visibleRect) > 0);
    [score scrollPoint:NSMakePoint(0, 300)];
    NSRect visible = score.visibleRect;
    [panel update:&r slot:1];
    [panel update:&r slot:16];
    assert(NSEqualRects(visible, score.visibleRect));
    resize(panel, 550, 520);
    resize(panel, 1260, 300);
    panel.zoom = 32;
    [panel scale:nil];
    assert(score.textContainerInset.width > [@"118" sizeWithAttributes:@{NSFontAttributeName:score.font}].width);

    // Automation moved to slot 11. The pending edit still belongs to 2.
    [panel loadSource:@"" slot:2 caret:0];
    [score insertText:@"a🌙" replacementRange:NSMakeRange(0, 0)];
    [score insertTab:nil];
    [panel listen:nil];
    messages = NSMutableArray.array;
    editor_poll((__bridge void *)panel, 11, &r, NULL, receive);
    assert(([messages isEqual:@[@[@"edited",@2,@"a🌙  "], @[@"toggle",@0,@""]]]));
    [score.undoManager undo];
    assert([score.string isEqual:@""] && panel.dirty);
    assert(editor_poll((__bridge void *)panel, 2, NULL, NULL, receive));
    assert(([messages.lastObject isEqual:@[@"edited",@2,@""]]));
    panel.host = nil;
    [panel close];
}

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyProhibited];
        assert(app.activationPolicy == NSApplicationActivationPolicyProhibited);
        check_editor((double[]){.11,.11,.11,.97,.58,.23,.25,.89,.86});
        check_editor((double[]){.86,.86,.86,.62,.24,.12,.02,.34,.46});
        puts("Editor resize, scrolling, Unicode highlights, zoom, undo and slot ownership passed.");
    }
}
