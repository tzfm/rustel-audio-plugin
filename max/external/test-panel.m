// Exercise the AppKit editor offscreen without a running Max or Live.
#import "panel.m"
#include <assert.h>
#include <stdio.h>

@interface HiddenPanel : RustelWindow
@property NSWindow *host;
@property BOOL simulateVisible;
@end

@implementation HiddenPanel
- (NSWindow *)parentWindow { return self.host; }
- (BOOL)isVisible { return self.simulateVisible || [super isVisible]; }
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

static NSEvent *mouse_event(HiddenPanel *panel, NSEventType type, CGFloat y) {
    return [NSEvent mouseEventWithType:type location:NSMakePoint(350, y)
        modifierFlags:0 timestamp:0 windowNumber:panel.windowNumber context:nil
        eventNumber:1 clickCount:1 pressure:1];
}

static NSMutableArray *messages;
static void receive(__unused void *owner, const char *name, long slot, const char *text) {
    [messages addObject:@[@(name), @(slot), text ? @(text) : @""]];
}

static void check_drag(HiddenPanel *panel, const report *state) {
    resize(panel, 700, 300);
    NSView *grip = [panel.contentView hitTest:NSMakePoint(350, 296)];
    assert([grip isKindOfClass:RustelDivider.class]);
    NSRange selection = panel.score.selectedRange;
    NSPoint origin = panel.score.visibleRect.origin;
    messages = NSMutableArray.array;
    panel.simulateVisible = YES;
    [grip mouseDown:mouse_event(panel, NSEventTypeLeftMouseDown, 296)];
    // Simulate a 1 kHz pointer and the actual 20 Hz Max poll without sleeps.
    for (int tick = 0; tick < 20; ++tick) {
        NSRect previous = panel.frame;
        for (int i = 1; i <= 50; ++i) {
            CGFloat y = tick % 2 ? 246 + i : 296 - i;
            [grip mouseDragged:mouse_event(panel, NSEventTypeLeftMouseDragged, y)];
            assert(NSEqualRects(panel.frame, previous));
        }
        editor_poll((__bridge void *)panel, 16, state, NULL, receive);
        assert(NSEqualRects(panel.frame, NSMakeRect(9, 215, 700, tick % 2 ? 300 : 250)));
    }
    [grip mouseDragged:mouse_event(panel, NSEventTypeLeftMouseDragged, 412)];
    [grip mouseUp:mouse_event(panel, NSEventTypeLeftMouseUp, 420)];
    assert(NSHeight(panel.frame) == 424 && NSMinY(panel.frame) == 215);
    assert(NSEqualRanges(selection, panel.score.selectedRange));
    assert(NSEqualPoints(origin, panel.score.visibleRect.origin));
    assert(!panel.dirty && messages.count == 0);

    // Dismissing the editor mid-drag must ignore any late release.
    [grip mouseDown:mouse_event(panel, NSEventTypeLeftMouseDown, 420)];
    panel.simulateVisible = NO;
    [grip mouseDragged:mouse_event(panel, NSEventTypeLeftMouseDragged, 230)];
    [grip mouseUp:mouse_event(panel, NSEventTypeLeftMouseUp, 220)];
    assert(panel.preferredHeight == 424 && NSHeight(panel.frame) == 424);
}

static void removeOnEdit(void *owner, const char *name, long slot, const char *text) {
    receive(owner, name, slot, text);
    if (text) editor_free(owner);
}

static void check_preview(HiddenPanel *panel) {
    messages = NSMutableArray.array;
    report r = {0};
    void *handle = (__bridge void *)panel;
    editor_poll(handle, 16, &r, NULL, receive);
    assert(panel.play.enabled && [panel.play.title isEqual:@"Play"]);
    [panel listen:nil];
    assert(panel.toggle);
    r.running = r.host_running = 1;
    editor_poll(handle, 16, &r, NULL, receive);
    assert(!panel.play.enabled && [panel.play.title isEqual:@"Play"]);
    assert(!panel.toggle && messages.count == 0);
    [panel.play performClick:nil];
    NSEvent *shortcut = [NSEvent keyEventWithType:NSEventTypeKeyDown
        location:NSZeroPoint modifierFlags:NSEventModifierFlagCommand timestamp:0
        windowNumber:panel.windowNumber context:nil characters:@"\r"
        charactersIgnoringModifiers:@"\r" isARepeat:NO keyCode:36];
    assert([panel.score performKeyEquivalent:shortcut]);
    r.running = r.host_running = 0;
    editor_poll(handle, 16, &r, NULL, receive);
    assert(panel.play.enabled && messages.count == 0);
    r.previewing = 1;
    editor_poll(handle, 16, &r, NULL, receive);
    assert([panel.play.title isEqual:@"Stop"]);
    r.previewing = 0;
    r.tailing = 1;
    editor_poll(handle, 16, &r, NULL, receive);
    assert([panel.play.title isEqual:@"Cut"]);
    assert([panel.score performKeyEquivalent:shortcut]);
    r.tailing = 0;
    editor_poll(handle, 16, &r, NULL, receive);
    assert([panel.play.title isEqual:@"Play"]);
    assert(([messages isEqual:@[@[@"toggle",@0,@""]]]));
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
    check_drag(panel, &r);
    check_preview(panel);
    resize(panel, 550, 520);
    resize(panel, 1260, 300);
    panel.zoom = 32;
    [panel scale:nil];
    assert(score.textContainerInset.width > [@"118" sizeWithAttributes:@{NSFontAttributeName:score.font}].width);

    // A slower typist can pause for a second between keystrokes. Simulate
    // the idle clock without relying on real sleeps in the test runner.
    void *draft = (__bridge void *)panel;
    messages = NSMutableArray.array;
    [panel loadSource:@"" slot:3 caret:0];
    [score insertText:@"s(" replacementRange:score.selectedRange];
    panel.changed -= 1.;
    assert(editor_pending(draft, 3) && !editor_pending(draft, 2));
    assert(!editor_poll(draft, 3, &r, NULL, receive));
    [score insertText:@"1)" replacementRange:score.selectedRange];
    panel.changed -= .6;
    assert(!editor_poll(draft, 3, &r, NULL, receive) && messages.count == 0);
    panel.changed -= 1.;
    assert(editor_poll(draft, 3, &r, NULL, receive));
    assert(!editor_pending(draft, 3));
    assert(([messages isEqual:@[@[@"edited",@3,@"s(1)"]]]));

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

    // Invalid UTF-8 and stale recalls cannot replace a draft. On close
    // deliver the edit but discard a queued selection that would reopen it.
    [panel loadSource:@"one\r\ntwo\r🌙" slot:2 caret:10];
    void *handle = (__bridge void *)panel;
    assert(editor_open(handle, 2, -1, rgb, "\xff", 40) == handle);
    assert([score.string isEqual:@"one\ntwo\n🌙"]);
    [score insertText:@"!" replacementRange:score.selectedRange];
    [panel loadSource:@"stale recall" slot:2 caret:0];
    [panel.patterns selectItemAtIndex:6];
    [panel changePattern:nil];
    [messages removeAllObjects];
    editor_close(handle);
    assert(editor_poll(handle, 2, &r, NULL, receive));
    assert(([messages isEqual:@[@[@"edited",@2,@"one\ntwo\n🌙!"]]]));

    // The second editor owns independent pending changes. Its owner can
    // disappear from a synchronous outlet while a toggle is still queued.
    HiddenPanel *other = [[HiddenPanel alloc] initWithPalette:rgb];
    [other loadSource:@"" slot:4 caret:0];
    [other.score insertText:@"before\0after" replacementRange:NSMakeRange(0, 0)];
    [other listen:nil];
    [messages removeAllObjects];
    void *owned = (__bridge_retained void *)other;
    assert(editor_poll(owned, 4, &r, owned, removeOnEdit));
    assert(([messages isEqual:@[@[@"edited",@4,@"before\uFFFDafter"]]]));
    assert(other.disposed && !panel.disposed);
}

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyProhibited];
        assert(app.activationPolicy == NSApplicationActivationPolicyProhibited);
        check_editor((double[]){.11,.11,.11,.97,.58,.23,.25,.89,.86});
        check_editor((double[]){.86,.86,.86,.62,.24,.12,.02,.34,.46});
        puts("Editor resize, Unicode, scrolling, zoom, transport, undo, ownership, close and removal passed.");
    }
}
