#include <windows.h>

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

// Keep the borderless client aligned with WebView2. A window region shapes
// the actual HWND (including native children) without adding a shadow frame.
extern "C" bool sm_window_corners(HWND window, bool fullscreen) {
    if (IsIconic(window)) return true;
    RECT bounds{};
    if (!GetWindowRect(window, &bounds)) return false;
    int width = bounds.right - bounds.left;
    int height = bounds.bottom - bounds.top;
    if (width <= 0 || height <= 0) return true;
    HRGN current = CreateRectRgn(0, 0, 0, 0);
    if (!current) return false;
    bool hasRegion = GetWindowRgn(window, current) != ERROR;
    if (fullscreen || IsZoomed(window)) {
        DeleteObject(current);
        return !hasRegion || SetWindowRgn(window, nullptr, TRUE);
    }
    int diameter = MulDiv(16, GetDpiForWindow(window), 96);
    HRGN rounded = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
    bool unchanged = hasRegion && rounded && EqualRgn(current, rounded);
    DeleteObject(current);
    if (!rounded) return false;
    // SetWindowRgn sends window-position messages and owns the region on success.
    if (!unchanged && SetWindowRgn(window, rounded, TRUE)) return true;
    DeleteObject(rounded);
    return unchanged;
}

extern "C" bool sm_probe_corners(HWND window) {
    RECT rect{};
    if (!GetWindowRect(window, &rect)) return false;
    int right = rect.right - rect.left - 1, bottom = rect.bottom - rect.top - 1;
    HRGN region = CreateRectRgn(0, 0, 0, 0);
    if (!region) return false;
    bool ok = GetWindowRgn(window, region) == COMPLEXREGION &&
        !PtInRegion(region, 0, 0) && !PtInRegion(region, right, 0) &&
        !PtInRegion(region, 0, bottom) && !PtInRegion(region, right, bottom) &&
        PtInRegion(region, right / 2, 0) && PtInRegion(region, right, bottom / 2) &&
        PtInRegion(region, right / 2, bottom) && PtInRegion(region, 0, bottom / 2) &&
        sm_window_corners(window, true) && GetWindowRgn(window, region) == ERROR &&
        sm_window_corners(window, false) && GetWindowRgn(window, region) == COMPLEXREGION;
    DeleteObject(region);
    return ok;
}
