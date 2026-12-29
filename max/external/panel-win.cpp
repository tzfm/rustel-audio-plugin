// An owned, borderless overlay. Only Max's UI queue talks to the device.
// Window messages change local state and editor_poll delivers the changes.
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#define NOMINMAX
#include <windows.h>
#include <windowsx.h>
#include <commctrl.h>
#include <richedit.h>
#include <richole.h>
#include <tom.h>
#include <algorithm>
#include <cmath>
#include <cwchar>
#include <memory>
#include <string>
#include <vector>
#include "panel.h"

extern "C" IMAGE_DOS_HEADER __ImageBase;

namespace {
constexpr wchar_t ClassName[] = L"RustelMaxEditor";
constexpr UINT Dispose = WM_APP + 91;
enum { Score = 101, Patterns, Play, Smaller, Larger, Collapse, Tempo, Status, Position };
const auto module = reinterpret_cast<HINSTANCE>(&__ImageBase);

std::wstring wide(const char *s) {
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s, -1, nullptr, 0);
    if (!n) return {};
    std::wstring text(n, 0);
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s, -1, text.data(), n);
    text.pop_back();
    return text;
}

std::string utf8(const std::wstring &s) {
    int n = WideCharToMultiByte(CP_UTF8, 0, s.data(), int(s.size()), nullptr, 0, nullptr, nullptr);
    std::string text(n, 0);
    WideCharToMultiByte(CP_UTF8, 0, s.data(), int(s.size()), text.data(), n, nullptr, nullptr);
    return text;
}

COLORREF color(const double *rgb) {
    auto channel = [](double x) { return std::lround(std::clamp(x, 0., 1.) * 255); };
    return RGB(channel(rgb[0]), channel(rgb[1]), channel(rgb[2]));
}

COLORREF blend(COLORREF a, COLORREF b, int percent) {
    auto mix = [percent](int x, int y) { return x + (y - x) * percent / 100; };
    return RGB(mix(GetRValue(a), GetRValue(b)), mix(GetGValue(a), GetGValue(b)),
               mix(GetBValue(a), GetBValue(b)));
}

struct Panel {
    HWND window{}, host{}, score{};
    HMODULE rich = LoadLibraryExW(L"Msftedit.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    DWORD thread = GetCurrentThreadId();
    HFONT labelFont{}, lineFont{};
    HBRUSH header{}, paper{};
    COLORREF bg{}, fg{}, accent{}, highlight{}, dim{};
    int dpi = 96, zoom = 15, height = 300, bottom = 217, drag = 0;
    int toolbarWidth = -1, clientHeight = 0;
    long slot = 0, choose = 0;
    bool toggle = false, dirty = false, composing = false, internal = false;
    bool stale = false, repaint = true;
    unsigned polling = 0;
    bool disposed = false;
    ULONGLONG changed = 0;
    std::wstring text;
    std::vector<long> lines;
    std::vector<COLORREF> syntax;
    std::vector<int32_t> events;
    std::vector<CHARRANGE> lit;

    ~Panel() {
        if (window) DestroyWindow(window);
        UnregisterClassW(ClassName, module);
        if (rich) FreeLibrary(rich);
        DeleteObject(header);
        DeleteObject(paper);
        DeleteObject(labelFont);
        DeleteObject(lineFont);
    }

    int px(int units) const { return MulDiv(units, dpi, 96); }
    HWND item(int id) const { return GetDlgItem(window, id); }
    bool visible() const { return window && IsWindowVisible(window); }
    void label(int id, const wchar_t *value) {
        wchar_t old[512]{};
        GetWindowTextW(item(id), old, 512);
        if (wcscmp(old, value)) SetWindowTextW(item(id), value);
    }
    void listen() {
        if (!IsWindowEnabled(item(Play))) return;
        changed = 0;
        toggle = true;
    }
    void preview(const report &info) {
        HWND button = item(Play);
        bool enabled = !info.host_running;
        // Live can start between a click and the next Max poll.
        if (!enabled) toggle = false;
        if (bool(IsWindowEnabled(button)) != enabled) EnableWindow(button, enabled);
        label(Play, !enabled ? L"Play" : info.previewing ? L"Stop" : info.tailing ? L"Cut" : L"Play");
    }
    void close() {
        // A queued choose would reopen this instance on the next poll.
        choose = 0;
        toggle = false;
        changed = 0;
        if (GetCapture() == window) ReleaseCapture();
        ShowWindow(window, SW_HIDE);
    }
    void dispose() {
        disposed = true;
        if (!polling) delete this;
    }
    void invalidateGutter() {
        RECT r;
        GetClientRect(window, &r);
        r.right = px(48);
        InvalidateRect(window, &r, FALSE);
    }

    bool create(HWND owner, const double *rgb);
    void layout();
    void resize();
    void scale(int delta);
    void paint();
    void load(long index, const char *source, long caret);
    bool read();
    void tokenize();
    void paintEvents(const report &info, int count);
    void update(long active, const report &info);
    static LRESULT CALLBACK wndProc(HWND, UINT, WPARAM, LPARAM);
    static LRESULT CALLBACK editProc(HWND, UINT, WPARAM, LPARAM, UINT_PTR, DWORD_PTR);
};

bool Panel::create(HWND owner, const double *rgb) {
    if (!rich) return false;
    host = owner;
    dpi = host ? int(GetDpiForWindow(host)) : int(GetDpiForSystem());
    bg = color(rgb);
    fg = rgb[1] < .5 ? RGB(240,240,240) : RGB(30,30,30);
    accent = color(rgb + 3);
    highlight = color(rgb + 6);
    dim = blend(bg, fg, 55);
    header = CreateSolidBrush(blend(bg, fg, 10));
    paper = CreateSolidBrush(bg);

    WNDCLASSW wc{};
    wc.hInstance = module;
    wc.lpszClassName = ClassName;
    wc.lpfnWndProc = wndProc;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
    window = CreateWindowExW(WS_EX_TOOLWINDOW, ClassName, L"rustel", WS_POPUP | WS_CLIPCHILDREN,
                             0, 0, px(850), px(300), host, nullptr, module, this);
    if (!window) return false;
    auto child = [&](int id, LPCWSTR type, LPCWSTR title, DWORD style) {
        return CreateWindowExW(0, type, title, WS_CHILD | WS_VISIBLE | style, 0, 0, 0, 0,
                               window, reinterpret_cast<HMENU>(INT_PTR(id)), module, nullptr);
    };
    score = child(Score, MSFTEDIT_CLASS, L"", ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL |
                  ES_NOOLEDRAGDROP | WS_VSCROLL | WS_TABSTOP);
    HWND combo = child(Patterns, L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP);
    if (!score || !combo || !SetWindowSubclass(score, editProc, 1, DWORD_PTR(this))) return false;
    for (int i = 1; i <= 16; ++i) {
        wchar_t name[20];
        swprintf_s(name, L"Pattern %02d", i);
        SendMessageW(combo, CB_ADDSTRING, 0, LPARAM(name));
    }
    for (auto id : {Tempo, Status, Position})
        if (!child(id, L"STATIC", L"", SS_CENTERIMAGE | SS_ENDELLIPSIS | SS_NOPREFIX)) return false;
    const wchar_t *titles[] = {L"Play", L"A−", L"A+", L"⌄"};
    for (int id = Play; id <= Collapse; ++id)
        if (!child(id, L"BUTTON", titles[id-Play], BS_OWNERDRAW | WS_TABSTOP)) return false;

    SendMessageW(score, EM_EXLIMITTEXT, 0, 0x7ffffffe);
    SendMessageW(score, EM_SETBKGNDCOLOR, 0, bg);
    CHARFORMAT2W font{};
    font.cbSize = sizeof(font);
    font.dwMask = CFM_FACE | CFM_SIZE | CFM_COLOR | CFM_BACKCOLOR;
    font.yHeight = 225; // 15 logical pixels at 96 dpi
    font.crTextColor = fg;
    font.crBackColor = bg;
    wcscpy_s(font.szFaceName, L"Consolas");
    SendMessageW(score, EM_SETCHARFORMAT, SCF_DEFAULT, LPARAM(&font));
    SendMessageW(score, EM_SETEVENTMASK, 0, ENM_CHANGE | ENM_SCROLL | ENM_SELCHANGE);
    scale(0);
    return true;
}

// Preserve the bottom edge when the user drags the top or Live moves.
void Panel::layout() {
    RECT r{};
    if (host) {
        if (IsIconic(host) || !GetWindowRect(host, &r)) return;
        int next = int(GetDpiForWindow(host));
        if (next && next != dpi) { dpi = next; scale(0); }
    } else {
        MONITORINFO monitor{sizeof(monitor)};
        if (!GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &monitor)) return;
        r = monitor.rcWork;
    }
    if (r.right - r.left < px(560) || r.bottom - r.top < px(300)) { close(); return; }
    int base = std::max(int(r.top) + px(205), int(r.bottom) - px(bottom));
    int h = std::min(px(height), base - int(r.top) - px(68));
    RECT next{r.left + px(9), base - h, r.right - px(9), base}, current{};
    GetWindowRect(window, &current);
    if (!EqualRect(&current, &next))
        SetWindowPos(window, nullptr, next.left, next.top, next.right - next.left, h,
                     SWP_NOACTIVATE | SWP_NOZORDER);
}

void Panel::resize() {
    RECT r{};
    GetClientRect(window, &r);
    clientHeight = r.bottom;
    // SetWindowPos lets Windows combine paints. A vertical drag changes
    // only the score's viewport, never the controls above it.
    constexpr UINT flags = SWP_NOACTIVATE | SWP_NOZORDER;
    SetWindowPos(score, nullptr, px(48), px(37), r.right - px(48), r.bottom - px(40), flags);
    if (toolbarWidth == r.right) {
        invalidateGutter();
        return;
    }
    toolbarWidth = r.right;
    auto place = [&](int id, int x, int width, int h = 24) {
        SetWindowPos(item(id), nullptr, x, px(10), std::max(0,width), px(h), flags);
    };
    place(Patterns, px(9), px(116), 360);
    place(Tempo, px(134), px(150));
    place(Status, px(288), r.right - px(610));
    place(Position, r.right - px(312), px(130));
    ShowWindow(item(Status), r.right < px(650) ? SW_HIDE : SW_SHOWNA);
    ShowWindow(item(Position), r.right < px(604) ? SW_HIDE : SW_SHOWNA);
    place(Smaller, r.right - px(171), px(32));
    place(Larger, r.right - px(137), px(32));
    place(Play, r.right - px(94), px(56));
    place(Collapse, r.right - px(36), px(30));
    InvalidateRect(window, nullptr, FALSE);
}

void Panel::scale(int delta) {
    zoom = std::clamp(zoom + delta, 11, 32);
    if (!delta) {
        toolbarWidth = -1; // DPI changes also affect the toolbar's height and margins.
        HFONT old = labelFont;
        labelFont = CreateFontW(-px(13),0,0,0,FW_MEDIUM,0,0,0,DEFAULT_CHARSET,0,0,0,0,L"Segoe UI");
        for (int id = Patterns; id <= Position; ++id)
            SendMessageW(item(id), WM_SETFONT, WPARAM(labelFont), TRUE);
        DeleteObject(old);
        DeleteObject(lineFont);
        lineFont = CreateFontW(-px(12),0,0,0,FW_NORMAL,0,0,0,DEFAULT_CHARSET,0,0,0,0,L"Consolas");
    }
    SendMessageW(score, EM_SETZOOM, zoom, 15);
    resize();
}

// A gutter outside the RichEdit control. Use its actual display lines so
// wrapped continuations never acquire a new source line number.
void Panel::paint() {
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(window, &ps);
    RECT area;
    GetClientRect(window, &area);
    FillRect(dc, &area, header);
    RECT grip{area.right/2-px(24), px(3), area.right/2+px(24), px(5)};
    SetDCBrushColor(dc, dim);
    FillRect(dc, &grip, HBRUSH(GetStockObject(DC_BRUSH)));
    RECT gutter{0, px(37), px(48), area.bottom - px(3)};
    FillRect(dc, &gutter, paper);
    IntersectClipRect(dc, 0, gutter.top, gutter.right, gutter.bottom);
    HGDIOBJ old = SelectObject(dc, lineFont);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, dim);
    long start = long(SendMessageW(score, EM_GETFIRSTVISIBLELINE, 0, 0));
    long limit = long(SendMessageW(score, EM_GETLINECOUNT, 0, 0));
    for (long row = start; row < limit; ++row) {
        long index = long(SendMessageW(score, EM_LINEINDEX, row, 0));
        POINT pt{};
        SendMessageW(score, EM_POSFROMCHAR, WPARAM(&pt), index);
        int y = gutter.top + pt.y;
        if (y >= gutter.bottom || index < 0) break;
        auto line = std::lower_bound(lines.begin(), lines.end(), index);
        if (line == lines.end() || *line != index) continue;
        wchar_t number[16];
        swprintf_s(number, L"%ld", long(line - lines.begin()) + 1);
        RECT cell{0, y, px(39), y + px(zoom + 2)};
        DrawTextW(dc, number, -1, &cell, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
    }
    SelectObject(dc, old);
    EndPaint(window, &ps);
}

// RichEdit stores a single CR per paragraph, so LF source offsets stay
// valid in the control. WM_GETTEXT would expand each CR to CRLF.
bool Panel::read() {
    if (composing) return false;
    if (!stale) return true;
    GETTEXTLENGTHEX length{GTL_NUMCHARS | GTL_PRECISE, 1200};
    LRESULT n = SendMessageW(score, EM_GETTEXTLENGTHEX, WPARAM(&length), 0);
    if (n < 0) return false;
    std::wstring value(size_t(n) + 1, 0);
    GETTEXTEX req{DWORD(value.size() * sizeof(wchar_t)), GT_RAWTEXT, 1200, nullptr, nullptr};
    LRESULT copied = SendMessageW(score, EM_GETTEXTEX, WPARAM(&req), LPARAM(value.data()));
    if (copied != n) return false; // Keep dirty and retry instead of committing a partial buffer.
    value.resize(size_t(copied));
    std::replace(value.begin(), value.end(), L'\r', L'\n');
    text.swap(value);
    stale = false;
    repaint = true;
    return true;
}

void Panel::load(long index, const char *source, long caret) {
    if (!read() || dirty) return;
    std::wstring next = source ? wide(source) : text;
    if (source && *source && next.empty()) return; // Invalid UTF-8 must not clear the score.
    if (next.find(L'\r') != std::wstring::npos) {
        size_t dest = 0;
        for (size_t i = 0; i < next.size(); ++i) {
            wchar_t c = next[i];
            if (c == L'\r' && next[i+1] == L'\n') ++i;
            next[dest++] = c == L'\r' ? L'\n' : c;
        }
        next.resize(dest);
    }
    if (index != slot || text != next) {
        internal = true;
        BOOL loaded = SetWindowTextW(score, next.c_str());
        internal = false;
        if (!loaded) return;
        slot = index;
        text = std::move(next);
        SendMessageW(item(Patterns), CB_SETCURSEL, slot - 1, 0);
        SendMessageW(score, EM_EMPTYUNDOBUFFER, 0, 0);
        repaint = true;
        if (caret < 0) caret = 0;
    }
    if (caret >= 0) {
        caret = std::min(caret, long(text.size()));
        SendMessageW(score, EM_SETSEL, caret, caret);
        SendMessageW(score, EM_SCROLLCARET, 0, 0);
    }
}

void Panel::tokenize() {
    lines.assign(1, 0);
    syntax.assign(text.size(), fg);
    auto word = [](wchar_t c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
               (c >= '0' && c <= '9') || c == '_';
    };
    for (size_t i = 0; i < text.size();) {
        size_t begin = i;
        wchar_t ch = text[i++];
        COLORREF ink = accent;
        if (ch == '\n') { lines.push_back(long(i)); continue; }
        if (ch == '/' && text[i] == '/') {
            while (i < text.size() && text[i] != '\n') ++i;
            ink = dim;
        } else if (ch == '"' || ch == '\'') {
            while (i < text.size() && text[i] != '\n') {
                if (text[i++] == ch) break;
                if (text[i-1] == '\\' && i < text.size() && text[i] != '\n') ++i;
            }
            ink = highlight;
        } else if (word(ch)) {
            while (i < text.size() && word(text[i])) ++i;
            if (text[i] != '(' && !(ch >= '0' && ch <= '9')) continue;
        } else if (ch != '$' && ch != ':') continue;
        std::fill(syntax.begin()+begin, syntax.begin()+i, ink);
    }
    invalidateGutter();
}

// Format independent TOM ranges, never the current selection. Suspend undo
// only while coloring and repaint just the previous and new event spans.
void Panel::paintEvents(const report &info, int count) {
    if (!repaint && int(events.size()) == count &&
        std::equal(events.begin(), events.end(), info.ranges)) return;
    if (repaint) tokenize();
    std::vector<CHARRANGE> next;
    if (count) {
        std::string bytes = utf8(text);
        auto offset = [&](int i) -> long {
            if (!i) return 0;
            int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, bytes.data(), i, nullptr, 0);
            return n ? n : -1;
        };
        for (int i = 0; i + 1 < count; i += 2) {
            int a = info.ranges[i], b = info.ranges[i+1];
            if (a < 0 || b <= a || b > int(bytes.size())) continue;
            CHARRANGE range{offset(a), offset(b)};
            if (range.cpMin >= 0 && range.cpMax > range.cpMin) next.push_back(range);
        }
    }
    IRichEditOle *ole = nullptr;
    ITextDocument *doc = nullptr;
    SendMessageW(score, EM_GETOLEINTERFACE, 0, LPARAM(&ole));
    if (!ole) return;
    ole->QueryInterface(IID_PPV_ARGS(&doc));
    ole->Release();
    if (!doc) return;

    internal = true;
    long ignored;
    doc->Freeze(&ignored);
    doc->Undo(tomSuspend, &ignored);
    auto apply = [&](long a, long b, COLORREF foreground, COLORREF background) {
        ITextRange *range = nullptr;
        ITextFont *font = nullptr;
        if (SUCCEEDED(doc->Range(a, b, &range))) {
            if (SUCCEEDED(range->GetFont(&font))) {
                font->SetForeColor(foreground);
                font->SetBackColor(background);
                font->Release();
            }
            range->Release();
        }
    };
    auto restore = [&](long a, long b) {
        while (a < b) {
            long end = a+1;
            while (end < b && syntax[end] == syntax[a]) ++end;
            apply(a, end, syntax[a], bg);
            a = end;
        }
    };
    if (repaint) restore(0, long(text.size()));
    else for (auto range : lit) restore(range.cpMin, range.cpMax);
    for (auto range : next) apply(range.cpMin, range.cpMax, bg, highlight);
    doc->Undo(tomResume, &ignored);
    doc->Unfreeze(&ignored);
    doc->Release();
    internal = repaint = false;
    lit.swap(next);
    events.assign(info.ranges, info.ranges + count);
}

void Panel::update(long active, const report &info) {
    wchar_t buf[128];
    const wchar_t *mode = info.host_running ? L"Live" : info.previewing ? L"Preview" : L"Stopped";
    swprintf_s(buf, L"%ls   ·   %.1f BPM", mode, info.tempo);
    label(Tempo, buf);
    if (slot != active) {
        swprintf_s(buf, L"Editing pattern %ld   ·   Device on pattern %ld", slot, active);
        label(Status, buf);
    } else label(Status, dirty ? L"Editing…" : wide(info.error).c_str());
    if (composing) return;
    paintEvents(info, slot == active && !dirty && !info.error[0] ? std::clamp(info.count,0,128) : 0);
    CHARRANGE selection{};
    SendMessageW(score, EM_EXGETSEL, 0, LPARAM(&selection));
    auto row = std::upper_bound(lines.begin(), lines.end(), selection.cpMin);
    if (row != lines.begin()) {
        swprintf_s(buf, L"Ln %ld   Col %ld", long(row - lines.begin()), selection.cpMin - row[-1] + 1);
        label(Position, buf);
    }
}

LRESULT CALLBACK Panel::editProc(HWND hwnd, UINT msg, WPARAM key, LPARAM lp, UINT_PTR, DWORD_PTR data) {
    auto &p = *reinterpret_cast<Panel *>(data);
    bool ctrl = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
    switch (msg) {
    case WM_IME_STARTCOMPOSITION: p.composing = true; break;
    case WM_IME_ENDCOMPOSITION: p.composing = false; break;
    case WM_KILLFOCUS: p.changed = 0; break;
    case WM_KEYDOWN:
        if (p.composing) break;
        if (key == VK_ESCAPE || (ctrl && key == 'W')) { p.close(); return 0; }
        if (ctrl) {
            if (key == VK_RETURN) { p.listen(); return 0; }
            if (key == VK_OEM_MINUS || key == VK_SUBTRACT) { p.scale(-1); return 0; }
            if (key == VK_OEM_PLUS || key == VK_ADD) { p.scale(1); return 0; }
            if (key == 'S') p.changed = 0;
            if (key == 'V') return SendMessageW(hwnd, EM_PASTESPECIAL, CF_UNICODETEXT, 0);
        }
        break;
    case WM_CHAR:
        if (key == VK_TAB) return SendMessageW(hwnd, EM_REPLACESEL, TRUE, LPARAM(L"  "));
        if (key == VK_ESCAPE || (ctrl && (key == '\r' || key == '\n' || key == 22 || key == 23)))
            return 0;
        break;
    case WM_PASTE: return SendMessageW(hwnd, EM_PASTESPECIAL, CF_UNICODETEXT, 0);
    case WM_VSCROLL:
    case WM_MOUSEWHEEL: p.invalidateGutter(); break;
    }
    return DefSubclassProc(hwnd, msg, key, lp);
}

LRESULT CALLBACK Panel::wndProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto *p = reinterpret_cast<Panel *>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_NCCREATE) {
        p = static_cast<Panel *>(reinterpret_cast<CREATESTRUCTW *>(lp)->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, LONG_PTR(p));
        p->window = hwnd;
    }
    if (!p) return DefWindowProcW(hwnd, msg, wp, lp);
    switch (msg) {
    case WM_NCDESTROY:
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        p->window = nullptr;
        break;
    case Dispose: p->dispose(); return 0;
    case WM_CLOSE: p->close(); return 0;
    case WM_ACTIVATE:
        if (LOWORD(wp) == WA_INACTIVE) p->changed = 0;
        break;
    case WM_SIZE:
        if (p->score && wp != SIZE_MINIMIZED) p->resize();
        return 0;
    case WM_SETCURSOR: {
        POINT pt;
        GetCursorPos(&pt);
        ScreenToClient(hwnd, &pt);
        if (pt.y < p->px(8)) { SetCursor(LoadCursorW(nullptr, IDC_SIZENS)); return TRUE; }
        break;
    }
    case WM_LBUTTONDOWN:
        if (GET_Y_LPARAM(lp) < p->px(8)) {
            p->drag = GET_Y_LPARAM(lp);
            SetCapture(hwnd);
        }
        return 0;
    case WM_MOUSEMOVE:
    case WM_LBUTTONUP:
        if (GetCapture() == hwnd) {
            // Let the existing 50 ms Max UI poll consume the latest
            // height. Always land at the exact release point, even if
            // no poll or final move was delivered during this drag.
            int pixels = p->clientHeight - GET_Y_LPARAM(lp) + p->drag;
            p->height = std::max(120, MulDiv(pixels, 96, p->dpi));
            if (msg == WM_LBUTTONUP) {
                ReleaseCapture();
                p->layout();
            }
        }
        return 0;
    case WM_PAINT: p->paint(); return 0;
    case WM_CTLCOLORSTATIC:
    case WM_CTLCOLORLISTBOX:
        SetTextColor(HDC(wp), p->fg);
        SetBkColor(HDC(wp), blend(p->bg, p->fg, 10));
        return LRESULT(p->header);
    case WM_DRAWITEM: {
        auto &draw = *reinterpret_cast<DRAWITEMSTRUCT *>(lp);
        if (draw.CtlType != ODT_BUTTON) break;
        wchar_t title[32];
        GetWindowTextW(draw.hwndItem, title, 32);
        FillRect(draw.hDC, &draw.rcItem, p->header);
        SetBkMode(draw.hDC, TRANSPARENT);
        SetTextColor(draw.hDC, draw.itemState & ODS_DISABLED ? p->dim :
                               draw.itemState & ODS_SELECTED ? p->highlight : p->fg);
        DrawTextW(draw.hDC, title, -1, &draw.rcItem, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
        return TRUE;
    }
    case WM_COMMAND: {
        int id = LOWORD(wp), code = HIWORD(wp);
        if (id == Score && !p->internal) {
            if (code == EN_CHANGE) {
                p->dirty = p->stale = true;
                p->changed = GetTickCount64();
            }
            if (code == EN_CHANGE || code == EN_VSCROLL) p->invalidateGutter();
        } else if (id == Patterns && code == CBN_SELCHANGE) {
            p->changed = 0;
            p->choose = 1 + long(SendMessageW(p->item(Patterns), CB_GETCURSEL, 0, 0));
        } else if (code == BN_CLICKED && id >= Play && id <= Collapse) {
            if (id == Collapse) p->close();
            else {
                if (id == Play) p->listen();
                else p->scale(id == Smaller ? -1 : 1);
                SetFocus(p->score);
            }
        }
        return 0;
    }
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

BOOL CALLBACK closeSibling(HWND other, LPARAM data) {
    auto *p = reinterpret_cast<Panel *>(data);
    if (other != p->window && GetWindow(other, GW_OWNER) == p->host &&
        GetClassLongPtrW(other, GCW_ATOM) == GetClassLongPtrW(p->window, GCW_ATOM) &&
        GetWindowLongPtrW(other, GWLP_HINSTANCE) == LONG_PTR(module))
        SendMessageW(other, WM_CLOSE, 0, 0);
    return TRUE;
}

Panel *local(void *editor) {
    auto *p = static_cast<Panel *>(editor);
    return p && p->thread == GetCurrentThreadId() && !p->disposed ? p : nullptr;
}

// A synchronous Max outlet can re-enter editor_open or remove the device.
// Delay destruction until the outermost poll returns, and stop sending
// messages as soon as the owner is gone.
struct Poll {
    Panel *p;
    explicit Poll(Panel *panel) : p(panel) { ++p->polling; }
    ~Poll() { if (!--p->polling && p->disposed) delete p; }
};
} // namespace

void *editor_open(void *editor, long slot, long caret, double rgb[9], const char *source, double y) {
    if (slot < 1 || slot > 16 || (editor && !local(editor))) return editor;
    try {
        HWND host = GetActiveWindow();
        if (host) host = GetAncestor(host, GA_ROOTOWNER);
        std::unique_ptr<Panel> fresh;
        auto *p = local(editor);
        if (!p || !p->window) {
            fresh = std::make_unique<Panel>();
            if (!fresh->create(host, rgb)) return editor;
            p = fresh.get();
        }
        if (y >= 0 || !p->visible()) {
            if (host && host != p->window && p->host != host) {
                SetWindowLongPtrW(p->window, GWLP_HWNDPARENT, LONG_PTR(host));
                p->host = host;
            }
            EnumThreadWindows(p->thread, closeSibling, LPARAM(p));
            POINT pt;
            RECT r;
            if (p->host && GetCursorPos(&pt) && GetWindowRect(p->host, &r)) {
                int inset = MulDiv(r.bottom - pt.y, 96, p->dpi) + int(std::max(0., y)) + 27;
                p->bottom = inset >= 120 && p->px(inset+100) < r.bottom-r.top ? inset : 217;
            }
            p->layout();
        }
        p->load(slot, source, caret);
        ShowWindow(p->window, SW_SHOW);
        SetFocus(p->score);
        if (fresh) {
            if (auto *old = local(editor)) old->dispose();
            fresh.release();
        }
        return p;
    } catch (...) { return editor; }
}

void editor_sync(void *editor, long slot, const char *source) {
    auto *p = local(editor);
    if (!p || !p->visible() || p->dirty || p->composing || slot != p->slot) return;
    try { p->load(slot, source, -1); } catch (...) {}
}

int editor_poll(void *editor, long slot, const report *info, void *owner, editor_event send) {
    auto *p = local(editor);
    if (!p || !p->window) return 0;
    Poll hold(p);
    int edited = 0;
    try {
        if (info) p->preview(*info);
        if (!p->read()) return 0;
        if (p->dirty &&
            (!info || !p->changed || GetTickCount64() - p->changed >= EDIT_IDLE_MS)) {
            auto text = utf8(p->text);
            p->dirty = false;
            edited = slot == p->slot;
            send(owner, "edited", p->slot, text.c_str());
        }
        if (!info || p->disposed) return edited;
        if (p->choose) {
            long next = p->choose;
            p->choose = 0;
            send(owner, "choose", next, nullptr);
            if (p->disposed) return edited;
        }
        if (p->toggle) {
            p->toggle = false;
            send(owner, "toggle", 0, nullptr);
        }
        if (!p->disposed && p->visible()) {
            p->layout();
            p->update(slot, *info);
        }
    } catch (...) {}
    return edited;
}

int editor_pending(void *editor, long slot) {
    auto *p = local(editor);
    return p && p->slot == slot && (p->dirty || p->composing);
}

int editor_visible(void *editor) {
    auto *p = local(editor);
    return p && p->visible();
}

void editor_close(void *editor) {
    auto *p = local(editor);
    if (p && p->window) p->close();
}

void editor_free(void *editor) {
    auto *p = static_cast<Panel *>(editor);
    if (!p) return;
    if (!p->window || local(p)) p->dispose();
    else PostMessageW(p->window, Dispose, 0, 0);
}
