// Real Win32 controls, with a throwaway owner in place of Live.
#define NOMINMAX
#include <windows.h>
#include <richedit.h>
#include <cstdio>
#include <cwchar>
#include <cstdlib>
#include <string>
#include <vector>
#include "panel.h"

#define CHECK(ok) do { if (!(ok)) { \
    std::fprintf(stderr, "Line %d failed %s\n", __LINE__, #ok); std::exit(1); \
} } while (0)

static std::vector<std::string> events;
static void receive(void *, const char *kind, long slot, const char *text) {
    events.push_back(std::string(kind) + std::to_string(slot) + (text ? text : ""));
}

static void removeOnEdit(void *owner, const char *kind, long slot, const char *text) {
    receive(nullptr, kind, slot, text);
    if (text) editor_free(owner);
}

static BOOL CALLBACK findEditor(HWND window, LPARAM data) {
    wchar_t name[80] = {};
    GetClassNameW(window, name, 80);
    if (std::wcscmp(name, L"RustelMaxEditor") != 0) return TRUE;
    *reinterpret_cast<HWND *>(data) = window;
    return FALSE;
}

static void checkPreview(void *panel, HWND window, HWND score) {
    HWND button = GetDlgItem(window, 103);
    report r{};
    auto poll = [&](const wchar_t *title) {
        editor_poll(panel, 2, &r, nullptr, receive);
        wchar_t text[8]{};
        GetWindowTextW(button, text, 8);
        CHECK(std::wcscmp(text, title) == 0);
        CHECK(bool(IsWindowEnabled(button)) == !r.host_running);
    };
    poll(L"Play");
    SendMessageW(button, BM_CLICK, 0, 0);
    r.running = r.host_running = 1;
    poll(L"Play");
    CHECK(events.empty()); // The click preceded Live's start.
    SendMessageW(window, WM_COMMAND, MAKEWPARAM(103, BN_CLICKED), LPARAM(button));
    BYTE keys[256];
    CHECK(GetKeyboardState(keys));
    BYTE original = keys[VK_CONTROL];
    keys[VK_CONTROL] = 0x80;
    CHECK(SetKeyboardState(keys));
    SendMessageW(score, WM_KEYDOWN, VK_RETURN, 0);
    keys[VK_CONTROL] = original;
    CHECK(SetKeyboardState(keys));
    r.running = r.host_running = 0;
    poll(L"Play");
    CHECK(events.empty()); // No deferred toggle on the first stopped poll.
    r.previewing = 1;
    poll(L"Stop");
    r.previewing = 0;
    r.tailing = 1;
    poll(L"Cut");
    SendMessageW(button, BM_CLICK, 0, 0);
    r.tailing = 0;
    poll(L"Play");
    CHECK(events.size() == 1 && events.front() == "toggle0");
    events.clear();
}

static void checkEditor(double *palette) {
    HWND host = CreateWindowExW(0, L"STATIC", L"Max test", WS_OVERLAPPEDWINDOW,
                                -4000, 0, 1100, 800, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(host);
    ShowWindow(host, SW_SHOWNOACTIVATE);
    SetActiveWindow(host);
    std::string source;
    for (int i = 0; i < 60; ++i) source += "// é 🌙 夜\nnote(\"eb4\")\n";
    const long start = long(source.rfind("eb4"));
    const long caret = MultiByteToWideChar(CP_UTF8, 0, source.c_str(), start, nullptr, 0);
    void *panel = editor_open(nullptr, 2, caret, palette, source.c_str(), 40);
    CHECK(panel && editor_visible(panel));
    HWND window = nullptr;
    EnumThreadWindows(GetCurrentThreadId(), findEditor, LPARAM(&window));
    CHECK(window);
    HWND score = GetDlgItem(window, 101), combo = GetDlgItem(window, 102);
    CHECK(score && combo && SendMessageW(combo, CB_GETCOUNT, 0, 0) == 16);
    CHECK(SendMessageW(combo, CB_GETCURSEL, 0, 0) == 1);
    report state{};
    state.tempo = 120;
    state.running = state.previewing = 1;
    state.count = 2;
    state.ranges[0] = start;
    state.ranges[1] = start + 3;
    editor_poll(panel, 2, &state, nullptr, receive);
    CHARRANGE selection{};
    SendMessageW(score, EM_EXGETSEL, 0, LPARAM(&selection));
    CHECK(selection.cpMin == caret && selection.cpMax == caret);
    SendMessageW(score, EM_SETSEL, caret, caret + 3);
    CHARFORMAT2W format{};
    format.cbSize = sizeof(format);
    SendMessageW(score, EM_GETCHARFORMAT, SCF_SELECTION, LPARAM(&format));
    auto channel = [&](int i) { return int(palette[i] * 255 + .5); };
    CHECK(format.crBackColor == RGB(channel(6), channel(7), channel(8)));
    SendMessageW(score, EM_SETSEL, caret, caret);
    CHECK(SendMessageW(score, EM_GETLINECOUNT, 0, 0) >= 120);
    SendMessageW(score, EM_LINESCROLL, 0, -12);
    LRESULT first = SendMessageW(score, EM_GETFIRSTVISIBLELINE, 0, 0);
    state.count = 0;
    editor_poll(panel, 2, &state, nullptr, receive);
    CHECK(first == SendMessageW(score, EM_GETFIRSTVISIBLELINE, 0, 0));
    CHECK(events.empty());
    checkPreview(panel, window, score);

    // Slot changes during a pending edit cannot redirect the edit.
    SendMessageW(score, EM_SETSEL, 0, -1);
    SendMessageW(score, EM_REPLACESEL, TRUE, LPARAM(L"// 🌙\rnote(\"d3\")"));
    CHECK(editor_pending(panel, 2) && !editor_pending(panel, 11));
    CHECK(!editor_poll(panel, 2, &state, nullptr, receive));
    CHECK(events.empty());
    SendMessageW(GetDlgItem(window, 103), BM_CLICK, 0, 0);
    editor_poll(panel, 11, &state, nullptr, receive);
    CHECK(events.size() == 2 && events[0] == "edited2// 🌙\nnote(\"d3\")" && events[1] == "toggle0");
    CHECK(SendMessageW(score, EM_CANUNDO, 0, 0));
    SendMessageW(combo, CB_SETCURSEL, 6, 0);
    SendMessageW(window, WM_COMMAND, MAKEWPARAM(102, CBN_SELCHANGE), LPARAM(combo));
    editor_poll(panel, 11, &state, nullptr, receive);
    CHECK(events.back() == "choose7");
    // A malformed sync must not erase the last good score. Newline
    // normalization keeps RichEdit positions aligned with the JS source.
    editor_sync(panel, 2, "one\r\ntwo\r🌙");
    editor_sync(panel, 2, "\xff");
    CHECK(SendMessageW(score, EM_GETLINECOUNT, 0, 0) == 3);
    SendMessageW(score, EM_SETSEL, 10, 10);
    SendMessageW(score, EM_REPLACESEL, TRUE, LPARAM(L"!"));
    editor_sync(panel, 2, "stale recall");
    SendMessageW(window, WM_COMMAND, MAKEWPARAM(102, CBN_SELCHANGE), LPARAM(combo));
    events.clear();

    // A second instance dismisses this one. Commit just the pending edit,
    // never a queued selection that would bring the old editor back.
    SetActiveWindow(host);
    void *other = editor_open(nullptr, 4, 0, palette, "other", 40);
    CHECK(other && editor_visible(other));
    CHECK(!editor_visible(panel));
    editor_poll(panel, 2, &state, nullptr, receive);
    CHECK(events.size() == 1 && events[0] == "edited2one\ntwo\n🌙!");
    editor_free(other);

    // Removal from inside the outlet callback must cancel later messages.
    CHECK(editor_open(panel, 2, -1, palette, nullptr, 40) == panel);
    SendMessageW(score, EM_SETSEL, 0, -1);
    SendMessageW(score, EM_REPLACESEL, TRUE, LPARAM(L""));
    SendMessageW(GetDlgItem(window, 103), BM_CLICK, 0, 0);
    events.clear();
    CHECK(editor_poll(panel, 2, &state, panel, removeOnEdit));
    CHECK(events.size() == 1 && events[0] == "edited2");
    CHECK(!IsWindow(window));
    DestroyWindow(host);
    events.clear();
}

int main() {
    CHECK(SUCCEEDED(OleInitialize(nullptr)));
    double dark[] = {.11,.11,.11,.97,.58,.23,.25,.89,.86};
    double light[] = {.86,.86,.86,.62,.24,.12,.02,.34,.46};
    checkEditor(dark);
    checkEditor(light);
    OleUninitialize();
    std::puts("Windows editor passed both palettes, scrolling, Unicode, slot ownership and transport.");
}
