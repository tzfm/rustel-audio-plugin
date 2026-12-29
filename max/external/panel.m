// The public device area has a fixed height. Anchor a borderless child
// panel just above it. This overlays the host and never changes its layout.
#import <AppKit/AppKit.h>
#include "panel.h"

@class RustelWindow;
@interface RustelScore : NSTextView
@end

@interface RustelWindow : NSPanel <NSTextViewDelegate, NSWindowDelegate>
@property RustelScore *score;
@property NSButton *play;
@property NSPopUpButton *patterns;
@property NSTextField *status, *position, *tempo;
@property NSColor *fg, *accent, *highlight;
@property NSRegularExpression *tokens;
@property NSData *lastRanges;
@property NSTimeInterval changed;
@property CGFloat bottomInset, preferredHeight;
- (void)layoutPanel;
- (void)anchorAt:(CGFloat)y;
@property NSInteger slot, choose, zoom;
@property BOOL dirty, toggle, disposed;
- (void)flush;
- (void)listen:(id)sender;
- (void)updatePreview:(const report *)info;
- (void)scale:(NSButton *)sender;
- (void)loadSource:(NSString *)code slot:(NSInteger)slot caret:(NSInteger)caret;
- (void)update:(const report *)info slot:(long)slot;
@end

// The engine and the JS bank use LF and NUL-terminated UTF-8 strings.
// A pasted NUL must not silently drop the remainder of a pattern.
static NSString *plainScore(NSString *source) {
    if ([source containsString:@"\r"]) {
        source = [source stringByReplacingOccurrencesOfString:@"\r\n" withString:@"\n"];
        source = [source stringByReplacingOccurrencesOfString:@"\r" withString:@"\n"];
    }
    if ([source containsString:@"\0"])
        source = [source stringByReplacingOccurrencesOfString:@"\0" withString:@"\uFFFD"];
    return source;
}

// The top edge is the only resize target. Keep the bottom on the device.
@interface RustelDivider : NSView
@property CGFloat anchor;
@end

@implementation RustelDivider
- (void)resetCursorRects { [self addCursorRect:self.bounds cursor:NSCursor.resizeUpDownCursor]; }
- (void)mouseDown:(NSEvent *)event {
    // The bottom of this borderless window stays fixed. Use the position
    // delivered with each event, even when the pointer has already moved.
    self.anchor = event.locationInWindow.y - NSHeight(self.window.frame);
}
- (void)mouseDragged:(NSEvent *)event {
    // Max's 50 ms UI poll already lays out the window. Keep just the
    // newest height between polls instead of resizing for every sample.
    RustelWindow *window = (RustelWindow *)self.window;
    if (window.isVisible) window.preferredHeight = event.locationInWindow.y - self.anchor;
}
- (void)mouseUp:(NSEvent *)event {
    RustelWindow *window = (RustelWindow *)self.window;
    if (!window.isVisible) return;
    window.preferredHeight = event.locationInWindow.y - self.anchor;
    [window layoutPanel];
}
- (void)drawRect:(NSRect)rect {
    RustelWindow *window = (RustelWindow *)self.window;
    [[window.fg colorWithAlphaComponent:.15] setFill];
    NSRectFill(self.bounds);
    [[window.fg colorWithAlphaComponent:.65] setFill];
    NSRectFill(NSMakeRect(floor(NSMidX(self.bounds))-24, 3, 48, 2));
}
@end

@implementation RustelScore
// Draw a gutter from actual layout fragments so soft wraps keep their
// original line number and scrolling never detaches it from the source.
- (void)drawRect:(NSRect)rect {
    // NSTextView clips the graphics context to the text container.
    [NSGraphicsContext saveGraphicsState];
    [super drawRect:rect];
    [NSGraphicsContext restoreGraphicsState];
    NSString *source = self.string;
    NSLayoutManager *layout = self.layoutManager;
    NSPoint origin = self.textContainerOrigin;
    NSRect visible = NSOffsetRect(rect, -origin.x, -origin.y);
    visible.origin.x = 0;
    visible.size.width = NSWidth(self.bounds);
    NSRange glyphs = [layout glyphRangeForBoundingRect:visible inTextContainer:self.textContainer];
    NSUInteger first = [layout characterRangeForGlyphRange:glyphs actualGlyphRange:NULL].location;
    __block NSUInteger number = 1;
    for (NSUInteger i = 0; i < MIN(first, source.length); ++i)
        if ([source characterAtIndex:i] == '\n') ++number;
    NSDictionary *ink = @{NSFontAttributeName:self.font,
        NSForegroundColorAttributeName:[self.textColor colorWithAlphaComponent:.44]};
    void (^draw)(CGFloat) = ^(CGFloat y) {
        NSString *n = [NSString stringWithFormat:@"%lu",number];
        [n drawAtPoint:NSMakePoint(origin.x - 10 - [n sizeWithAttributes:ink].width,
                                    origin.y + y) withAttributes:ink];
    };
    [layout enumerateLineFragmentsForGlyphRange:glyphs usingBlock:
        ^(NSRect line, __unused NSRect used, __unused NSTextContainer *container,
          NSRange range, __unused BOOL *stop) {
            if (!range.length) return;
            NSUInteger index = [layout characterIndexForGlyphAtIndex:range.location];
            if (!index || [source characterAtIndex:index-1] == '\n') draw(NSMinY(line));
            NSUInteger last = [layout characterIndexForGlyphAtIndex:NSMaxRange(range)-1];
            if (last < source.length && [source characterAtIndex:last] == '\n') ++number;
        }];
    if (layout.extraLineFragmentTextContainer && NSIntersectsRect(visible,layout.extraLineFragmentRect))
        draw(NSMinY(layout.extraLineFragmentRect));
}

// Keep editing shortcuts in the text view even if the DAW has its own
// menu item for the same key. Never install a process-wide event monitor.
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    RustelWindow *panel = (RustelWindow *)self.window;
    if (event.modifierFlags & NSEventModifierFlagCommand) {
        NSString *key = event.charactersIgnoringModifiers.lowercaseString;
        if ([key isEqual:@"a"]) [self selectAll:nil];
        else if ([key isEqual:@"c"]) [self copy:nil];
        else if ([key isEqual:@"x"]) [self cut:nil];
        else if ([key isEqual:@"v"]) [self pasteAsPlainText:nil];
        else if ([key isEqual:@"z"]) {
            if (event.modifierFlags & NSEventModifierFlagShift) [self.undoManager redo];
            else [self.undoManager undo];
        } else if ([key isEqual:@"\r"] || event.keyCode == 76) [panel listen:nil];
        else if ([key isEqual:@"w"]) [panel performClose:nil];
        else if ([key isEqual:@"-"] || [key isEqual:@"="] || [key isEqual:@"+"]) {
            panel.zoom += [key isEqual:@"-"] ? -1 : 1;
            [panel scale:nil];
        } else {
            if ([key isEqual:@"s"]) [panel flush];
            return [super performKeyEquivalent:event];
        }
        return YES;
    }
    return [super performKeyEquivalent:event];
}
- (void)cancelOperation:(id)sender { [self.window performClose:nil]; }
- (void)insertTab:(id)sender { [self insertText:@"  " replacementRange:self.selectedRange]; }
@end

static NSColor *color(double *rgb) {
    return [NSColor colorWithSRGBRed:rgb[0] green:rgb[1] blue:rgb[2] alpha:1];
}

@implementation RustelWindow

- (NSTextField *)label:(NSRect)frame {
    NSTextField *label = [NSTextField labelWithString:@""];
    label.frame = frame;
    label.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
    label.textColor = [self.fg colorWithAlphaComponent:.75];
    label.lineBreakMode = NSLineBreakByTruncatingTail;
    [self.contentView addSubview:label];
    return label;
}

- (NSButton *)button:(NSString *)text action:(SEL)action frame:(NSRect)frame {
    NSButton *button = [NSButton buttonWithTitle:text target:self action:action];
    button.bordered = NO;
    button.font = [NSFont systemFontOfSize:12 weight:NSFontWeightSemibold];
    button.contentTintColor = self.fg;
    button.frame = frame;
    button.autoresizingMask = NSViewMinXMargin | NSViewMinYMargin;
    [self.contentView addSubview:button];
    return button;
}

- (BOOL)canBecomeKeyWindow { return YES; }
- (BOOL)canBecomeMainWindow { return NO; }
- (void)performClose:(id)sender { [self close]; }

- (void)layoutPanel {
    NSWindow *host = self.parentWindow;
    NSRect area = host ? host.frame : (self.screen ?: NSScreen.mainScreen).visibleFrame;
    if (NSWidth(area) < 560 || NSHeight(area) < 300) {
        [self close];
        return;
    }
    CGFloat bottom = MIN(self.bottomInset, NSHeight(area)-205);
    CGFloat height = MIN(MAX(120, self.preferredHeight), NSHeight(area)-bottom-68);
    NSRect frame = NSMakeRect(NSMinX(area)+9, NSMinY(area)+bottom, NSWidth(area)-18, height);
    if (!NSEqualRects(self.frame,frame)) [self setFrame:frame display:NO];
}

- (void)windowDidResize:(NSNotification *)note {
    NSRect area = self.contentView.bounds;
    self.status.frame = NSMakeRect(288, NSHeight(area)-31, MAX(0,NSWidth(area)-610), 18);
    self.status.hidden = NSWidth(area) < 650;
    self.position.hidden = NSWidth(area) < 604;
}

- (void)anchorAt:(CGFloat)y {
    if (y < 0 && self.isVisible) return; // pattern change in this editor
    NSEvent *event = NSApp.currentEvent;
    NSWindow *host = event.window ?: NSApp.mainWindow;
    if (host == self || NSWidth(host.frame) < 560) host = NSApp.mainWindow;
    if (host == self || NSWidth(host.frame) < 560) host = nil;
    if (host) {
        for (NSWindow *other in host.childWindows.copy)
            if (other != self && [other isKindOfClass:RustelWindow.class]) [other close];
        if (host != self.parentWindow) {
            [self.parentWindow removeChildWindow:self];
            [host addChildWindow:self ordered:NSWindowAbove];
        }
    }
    NSRect area = host ? host.frame : NSScreen.mainScreen.visibleFrame;
    // Max reports local coordinates down from the display. Account for
    // its top margin and the Live title strip. No screen capture or AX.
    BOOL click = host && event.window == host &&
        (event.type == NSEventTypeLeftMouseDown || event.type == NSEventTypeLeftMouseUp);
    CGFloat pointer = click ? event.locationInWindow.y : NSEvent.mouseLocation.y - NSMinY(area);
    CGFloat inset = round(pointer + MAX(0,y) + 27);
    // A deferred Max message may arrive after the pointer left Device View.
    // Fall back to the standard height when the click can't be recovered.
    self.bottomInset = inset >= 120 && inset < NSHeight(area)-100 && (click || inset <= 434)
        ? inset : 217;
    [self layoutPanel];
}

- (instancetype)initWithPalette:(double *)rgb {
    CGFloat w = 850, h = 300;
    self = [super initWithContentRect:NSMakeRect(0,0,w,h)
                            styleMask:NSWindowStyleMaskBorderless
                              backing:NSBackingStoreBuffered defer:NO];
    if (!self) return nil;
    self.title = @"rustel";
    self.preferredHeight = h;
    self.movable = NO;
    self.hasShadow = NO;
    self.hidesOnDeactivate = YES;
    self.releasedWhenClosed = NO;
    self.delegate = self;
    self.collectionBehavior = NSWindowCollectionBehaviorFullScreenAuxiliary;
    BOOL dark = rgb[1] < .5;
    self.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    NSColor *bg = color(rgb);
    _fg = [NSColor colorWithWhite:dark ? .94 : .12 alpha:1];
    _accent = color(rgb + 3);
    _highlight = color(rgb + 6);
    self.backgroundColor = [bg blendedColorWithFraction:.10 ofColor:_fg];
    RustelDivider *divider = [[RustelDivider alloc] initWithFrame:NSMakeRect(0,h-8,w,8)];
    divider.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
    divider.toolTip = @"Drag to change editor height";
    [self.contentView addSubview:divider];
    _patterns = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(10,h-33,111,24) pullsDown:NO];
    _patterns.bordered = NO;
    _patterns.font = [NSFont systemFontOfSize:12 weight:NSFontWeightSemibold];
    for (int i = 1; i <= 16; i++)
        [_patterns addItemWithTitle:[NSString stringWithFormat:@"Pattern %02d", i]];
    _patterns.target = self;
    _patterns.action = @selector(changePattern:);
    _patterns.autoresizingMask = NSViewMinYMargin;
    [self.contentView addSubview:_patterns];
    _tempo = [self label:NSMakeRect(135,h-31,145,18)];
    _tempo.autoresizingMask = NSViewMinYMargin;
    _status = [self label:NSMakeRect(288,h-31,w-610,18)];
    _status.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
    _position = [self label:NSMakeRect(w-318,h-31,127,18)];
    _position.alignment = NSTextAlignmentRight;
    _position.autoresizingMask = NSViewMinXMargin | NSViewMinYMargin;
    _position.font = [NSFont monospacedDigitSystemFontOfSize:12 weight:NSFontWeightRegular];
    NSButton *close = [self button:@"⌄" action:@selector(performClose:) frame:NSMakeRect(w-36,h-32,30,23)];
    close.font = [NSFont systemFontOfSize:18 weight:NSFontWeightMedium];
    close.toolTip = @"Collapse editor  Esc";
    [close setAccessibilityLabel:@"Collapse editor"];
    _play = [self button:@"Play" action:@selector(listen:) frame:NSMakeRect(w-94,h-33,56,23)];
    _play.toolTip = @"Play or stop this pattern  ⌘↩";
    for (NSInteger i = 0; i <= 1; i++) {
        NSButton *b = [self button:i ? @"A+" : @"A−" action:@selector(scale:)
                             frame:NSMakeRect(w-171+i*34,h-33,32,23)];
        b.tag = i ? 1 : -1;
        b.toolTip = i ? @"Increase type size  ⌘+" : @"Decrease type size  ⌘−";
    }
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0,3,w,h-38)];
    scroll.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = NO;
    scroll.backgroundColor = bg;
    NSSize size = scroll.contentSize;
    _score = [[RustelScore alloc] initWithFrame:NSMakeRect(0,0,size.width,size.height)];
    _score.minSize = NSMakeSize(0, 0);
    _score.maxSize = NSMakeSize(CGFLOAT_MAX, CGFLOAT_MAX);
    _score.verticallyResizable = YES;
    _score.horizontallyResizable = NO;
    _score.autoresizingMask = NSViewWidthSizable;
    _score.textContainer.containerSize = NSMakeSize(size.width, CGFLOAT_MAX);
    _score.textContainer.widthTracksTextView = YES;
    _score.richText = NO;
    NSMutableParagraphStyle *style = [[NSMutableParagraphStyle alloc] init];
    style.lineSpacing = 4;
    _score.defaultParagraphStyle = style;
    _score.allowsUndo = YES;
    _score.usesFindBar = YES;
    _score.automaticQuoteSubstitutionEnabled = NO;
    _score.automaticDashSubstitutionEnabled = NO;
    _score.automaticTextReplacementEnabled = NO;
    _score.automaticSpellingCorrectionEnabled = NO;
    _score.continuousSpellCheckingEnabled = NO;
    _score.automaticLinkDetectionEnabled = NO;
    _score.smartInsertDeleteEnabled = NO;
    _score.backgroundColor = bg;
    _score.textColor = _fg;
    _score.insertionPointColor = _highlight;
    _score.selectedTextAttributes = @{NSBackgroundColorAttributeName:[_highlight colorWithAlphaComponent:.42]};
    [_score setAccessibilityLabel:@"Pattern code"];
    _score.delegate = self;
    scroll.documentView = _score;
    [self.contentView addSubview:scroll];
    _zoom = 15;
    [self scale:nil];
    _tokens = [NSRegularExpression regularExpressionWithPattern:
        @"(//[^\\n]*)|(\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])*')|(\\$[:]?|[a-zA-Z_]\\w*(?=\\s*\\()|\\b\\d+(?:\\.\\d+)?)"
        options:0 error:nil];
    return self;
}

- (void)scale:(NSButton *)sender {
    self.zoom = MAX(11, MIN(32, self.zoom + sender.tag));
    self.score.font = [NSFont monospacedSystemFontOfSize:self.zoom weight:NSFontWeightRegular];
    self.score.textContainerInset = NSMakeSize(MAX(48, ceil(self.zoom * 2.5) + 12), 10);
    self.lastRanges = nil;
    [self makeFirstResponder:self.score];
}

- (void)flush { self.changed = 0; }
- (void)listen:(id)sender {
    if (!self.play.enabled) return;
    [self flush];
    self.toggle = YES;
    [self makeFirstResponder:self.score];
}
- (void)updatePreview:(const report *)info {
    BOOL enabled = !info->host_running;
    // Live can start between a click and the next Max poll.
    if (!enabled) self.toggle = NO;
    if (self.play.enabled != enabled) {
        self.play.enabled = enabled;
        self.play.contentTintColor = enabled ? self.fg : [self.fg colorWithAlphaComponent:.45];
        self.play.toolTip = enabled ? @"Play or stop this pattern  ⌘↩" :
                                     @"Stop Live to preview this pattern";
    }
    NSString *action = !enabled ? @"Play" : info->previewing ? @"Stop" : info->tailing ? @"Cut" : @"Play";
    if (![self.play.title isEqual:action]) self.play.title = action;
}
- (void)changePattern:(id)sender {
    [self flush];
    self.choose = self.patterns.indexOfSelectedItem + 1;
}
- (void)windowWillClose:(NSNotification *)notification {
    // A queued choose would reopen a dismissed sibling on the next poll.
    self.choose = 0;
    self.toggle = NO;
    [self flush];
    [self.parentWindow removeChildWindow:self];
}
- (void)windowDidResignKey:(NSNotification *)notification { [self flush]; }

- (void)loadSource:(NSString *)code slot:(NSInteger)slot caret:(NSInteger)caret {
    if (!code || self.dirty || self.score.hasMarkedText) return;
    code = plainScore(code);
    if (slot != self.slot || ![code isEqualToString:self.score.string]) {
        self.slot = slot;
        self.title = [NSString stringWithFormat:@"rustel   ·   Pattern %02ld", (long)slot];
        [self.patterns selectItemAtIndex:slot-1];
        [self.score.undoManager removeAllActions];
        self.score.string = code;
        self.dirty = NO;
        self.lastRanges = nil;
        if (caret < 0) caret = 0;
    }
    if (caret >= 0) {
        self.score.selectedRange = NSMakeRange(MIN((NSUInteger)caret, code.length), 0);
        [self.score scrollRangeToVisible:self.score.selectedRange];
    }
    [self showPosition];
}

- (void)textViewDidChangeSelection:(NSNotification *)note { [self showPosition]; }
- (void)showPosition {
    NSString *source = self.score.string;
    NSUInteger caret = MIN(source.length, self.score.selectedRange.location);
    NSUInteger row = 1, column = 1;
    for (NSUInteger i = 0; i < caret; i++) {
        if ([source characterAtIndex:i] == '\n') { row++; column = 1; }
        else column++;
    }
    self.position.stringValue = [NSString stringWithFormat:@"Ln %lu   Col %lu", row, column];
}
- (void)textDidChange:(NSNotification *)note {
    self.dirty = YES;
    self.changed = NSProcessInfo.processInfo.systemUptime;
    self.lastRanges = nil;
}

// Syntax and event colors live in the layout manager. They never mutate
// text storage, the selection, the undo stack or the visible scroll rect.
- (void)paintEvents:(const report *)info count:(int)count {
    count = MIN(MAX(count, 0), (int)(sizeof(info->ranges) / sizeof(info->ranges[0])));
    NSData *key = [NSData dataWithBytes:info->ranges length:count * sizeof(int32_t)];
    if ([key isEqual:self.lastRanges]) return;
    self.lastRanges = key;
    NSString *source = self.score.string;
    NSRange all = NSMakeRange(0, source.length);
    NSLayoutManager *layout = self.score.layoutManager;
    [layout removeTemporaryAttribute:NSBackgroundColorAttributeName forCharacterRange:all];
    [layout removeTemporaryAttribute:NSForegroundColorAttributeName forCharacterRange:all];
    for (NSTextCheckingResult *match in [self.tokens matchesInString:source options:0 range:all]) {
        NSColor *ink = [match rangeAtIndex:1].location != NSNotFound ? [self.fg colorWithAlphaComponent:.6] :
            [match rangeAtIndex:2].location != NSNotFound ? self.highlight : self.accent;
        [layout addTemporaryAttribute:NSForegroundColorAttributeName value:ink forCharacterRange:match.range];
    }
    if (!count) return;
    NSData *utf8 = [source dataUsingEncoding:NSUTF8StringEncoding];
    for (int i = 0; i + 1 < count; i += 2) {
        int start = info->ranges[i], end = info->ranges[i+1];
        if (start < 0 || end <= start || (NSUInteger)end > utf8.length) continue;
        // rustel offsets count UTF-8 bytes, AppKit indexes UTF-16 units.
        const char *bytes = utf8.bytes;
        NSString *prefix = [[NSString alloc] initWithBytes:bytes length:start encoding:NSUTF8StringEncoding];
        NSString *token = [[NSString alloc] initWithBytes:bytes+start length:end-start encoding:NSUTF8StringEncoding];
        if (!prefix || !token) continue;
        NSRange span = NSMakeRange(prefix.length, token.length);
        [layout addTemporaryAttributes:@{NSBackgroundColorAttributeName:self.highlight,
            NSForegroundColorAttributeName:self.score.backgroundColor} forCharacterRange:span];
    }
}

- (void)update:(const report *)info slot:(long)slot {
    BOOL current = self.slot == slot;
    NSString *mode = info->host_running ? @"Live" : info->previewing ? @"Preview" : @"Stopped";
    NSString *tempo = [NSString stringWithFormat:@"%@   ·   %.1f BPM",mode,info->tempo];
    if (![self.tempo.stringValue isEqual:tempo]) self.tempo.stringValue = tempo;
    NSString *message = @"";
    BOOL error = current && info->error[0] && !self.dirty;
    if (!current) message = [NSString stringWithFormat:@"Editing pattern %ld    ·    Device on pattern %ld",
                             (long)self.slot, slot];
    else if (self.dirty) message = @"Editing…";
    else if (error) message = [NSString stringWithUTF8String:info->error] ?: @"Check the pattern";
    if (![self.status.stringValue isEqual:message]) {
        self.status.stringValue = message;
        self.status.toolTip = message;
        self.status.textColor = error ? self.accent : self.fg;
    }
    if (!self.score.hasMarkedText)
        [self paintEvents:info count:current && !self.dirty && !error ? info->count : 0];
}
@end

void *editor_open(void *editor, long slot, long caret, double rgb[9], const char *source, double y) {
    if (!NSThread.isMainThread || slot < 1 || slot > 16) return editor;
    RustelWindow *window = (__bridge RustelWindow *)editor;
    NSString *code = source ? [NSString stringWithUTF8String:source] : window.score.string;
    if (!code || window.disposed) return editor;
    if (!window) {
        window = [[RustelWindow alloc] initWithPalette:rgb];
        editor = (__bridge_retained void *)window;
    }
    [window loadSource:code slot:slot caret:caret];
    [window anchorAt:y];
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:window.score];
    return editor;
}

void editor_sync(void *editor, long slot, const char *source) {
    if (!editor || !source || !NSThread.isMainThread) return;
    RustelWindow *window = (__bridge RustelWindow *)editor;
    if (window.slot == slot && !window.dirty && window.isVisible)
        [window loadSource:[NSString stringWithUTF8String:source] slot:slot caret:-1];
}

// Max owns the scheduling. Don't retain a reference to a DSP object in
// a window or timer. Debounce changes, but flush on close or focus loss.
int editor_poll(void *editor, long slot, const report *info, void *owner, editor_event send) {
    if (!editor || !NSThread.isMainThread) return 0;
    RustelWindow *window = (__bridge RustelWindow *)editor;
    if (window.disposed) return 0;
    if (info) [window updatePreview:info];
    if (window.score.hasMarkedText) return 0;
    int edited = 0;
    if (window.dirty && (!info || !window.changed ||
        NSProcessInfo.processInfo.systemUptime - window.changed >= EDIT_IDLE_MS / 1000.)) {
        NSString *code = plainScore(window.score.string);
        const char *text = code.UTF8String;
        if (!text) return 0;
        window.dirty = NO;
        edited = window.slot == slot;
        send(owner, "edited", window.slot, text);
    }
    // Max outlets can synchronously close or remove the owning device.
    if (!info || window.disposed) return edited;
    if (window.choose) {
        long next = window.choose;
        window.choose = 0;
        send(owner, "choose", next, NULL);
        if (window.disposed) return edited;
    }
    if (window.toggle) {
        window.toggle = NO;
        send(owner, "toggle", 0, NULL);
    }
    if (!window.disposed && window.isVisible) {
        [window layoutPanel];
        [window update:info slot:slot];
    }
    return edited;
}

int editor_pending(void *editor, long slot) {
    if (!editor || !NSThread.isMainThread) return 0;
    RustelWindow *window = (__bridge RustelWindow *)editor;
    return window.slot == slot && (window.dirty || window.score.hasMarkedText);
}

int editor_visible(void *editor) {
    return editor && NSThread.isMainThread && [(__bridge RustelWindow *)editor isVisible];
}

void editor_close(void *editor) {
    if (editor && NSThread.isMainThread) [(__bridge RustelWindow *)editor close];
}
void editor_free(void *editor) {
    if (!editor) return;
    RustelWindow *window = (__bridge_transfer RustelWindow *)editor;
    window.disposed = YES;
    if (NSThread.isMainThread) [window close];
    else dispatch_async(dispatch_get_main_queue(), ^{ [window close]; });
}
