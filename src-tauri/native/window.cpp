#include <windows.h>
#include <commctrl.h>
#include <dwmapi.h>

using FontVisitor = void (*)(const wchar_t*, int, void*);
struct FontQuery { FontVisitor visit; void* context; };

static int CALLBACK visitFont(const LOGFONTW* font, const TEXTMETRICW*, DWORD, LPARAM data) {
    const auto query = reinterpret_cast<const FontQuery*>(data);
    const wchar_t* name = font->lfFaceName;
    if (*name && *name != L'@')
        query->visit(name, static_cast<int>(wcsnlen(name, LF_FACESIZE)), query->context);
    return 1;
}

extern "C" void sm_fonts(FontVisitor visit, void* context) {
    HDC dc = GetDC(nullptr);
    if (!dc) return;
    LOGFONTW filter{};
    filter.lfCharSet = DEFAULT_CHARSET;
    FontQuery query{visit,context};
    EnumFontFamiliesExW(dc,&filter,visitFont,reinterpret_cast<LPARAM>(&query),0);
    ReleaseDC(nullptr,dc);
}

// Keep Tao's activation and resize handling. Its borderless window still has
// WS_CAPTION for snap/resize, so DefWindowProc must not repaint the old frame
// when the ActiveX child gains or loses focus.
static LRESULT CALLBACK borderless(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp,
                                   UINT_PTR id, DWORD_PTR) {
    switch (msg) {
        case WM_NCPAINT: return 0;
        case WM_NCACTIVATE:
            if (!IsIconic(hwnd)) lp = -1;
            break;
        case WM_NCDESTROY:
            RemoveWindowSubclass(hwnd,borderless,id);
            break;
    }
    return DefSubclassProc(hwnd,msg,wp,lp);
}

// Windows 11 compositing supplies antialiased corners. Older compositors
// retain a square client instead of a jagged 1-bit window region.
static constexpr auto corners = static_cast<DWMWINDOWATTRIBUTE>(33);
static constexpr auto borderColor = static_cast<DWMWINDOWATTRIBUTE>(34);
extern "C" bool sm_window_corners(HWND window, bool fullscreen) {
    if (!SetWindowSubclass(window,borderless,1,0)) return false;
    if (IsIconic(window)) return true;
    const DWORD style = fullscreen || IsZoomed(window) ? 1 : 2;
    const COLORREF none = 0xfffffffe;
    DwmSetWindowAttribute(window,borderColor,&none,sizeof(none));
    DwmSetWindowAttribute(window,corners,&style,sizeof(style));
    return true;
}

extern "C" bool sm_probe_corners(HWND window) {
    DWORD_PTR data{};
    if (!GetWindowSubclass(window,borderless,1,&data)) return false;
    DWORD style{};
    bool supported = SUCCEEDED(DwmGetWindowAttribute(window,corners,&style,sizeof(style)));
    if (supported && style != 2) return false;
    if (!sm_window_corners(window,true)) return false;
    if (supported && (FAILED(DwmGetWindowAttribute(window,corners,&style,sizeof(style))) || style != 1))
        return false;
    return sm_window_corners(window,false);
}
