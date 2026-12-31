#define NOMINMAX
#include <windows.h>
#include <ocidl.h>
#include <wrl/client.h>
#import "mstscax.dll" raw_interfaces_only named_guids no_smart_pointers rename_namespace("rdp")
#include <algorithm>
#include <memory>
#include <array>
#include <oleauto.h>
#include <commctrl.h>
#include "rdp_keys.h"
using Microsoft::WRL::ComPtr;

// MS-RDPEDISP requires an even desktop width. Keep SmartSizing active
// during drags and when the server lacks the display update channel.
struct DisplaySize {
    bool follow = false;
    int width = 0, height = 0, retries = 0;
    ULONGLONG due = 0;

    void resize(int w, int h, ULONGLONG now) {
        if (!follow || w <= 0 || h <= 0) return;
        w = std::clamp(w,200,8192) & ~1;
        h = std::clamp(h,200,8192);
        if (width == w && height == h) return;
        width = w;
        height = h;
        retries = 0;
        due = now + 200;
    }

    void apply(rdp::IMsRdpClient10* client, ULONGLONG now) {
        if (!due || now < due) return;
        // Physical dimensions in mm at the neutral 96 DPI scale.
        HRESULT result = client->UpdateSessionDisplaySettings(
            width,height,MulDiv(width,254,960),MulDiv(height,254,960),0,100,100);
        // The channel may still be opening just after Connected becomes true.
        due = FAILED(result) && retries++ < 2 ? now + 1000 : 0;
    }
};

// Only called from the owning Win32 UI thread. Never expose COM to the webview.
struct Desktop {
    HWND hwnd = nullptr;
    std::array<int,5> cutout{};
    SIZE clipSize{};
    DisplaySize display;
    ComPtr<IUnknown> host;
    ComPtr<rdp::IMsRdpClient10> client;
    ComPtr<rdp::IMsRdpClientNonScriptable> keyboard;
    bool ole = false;
    HWND input = nullptr;
    HWINEVENTHOOK focusEvents = nullptr;
    inline static thread_local Desktop* visible = nullptr;
    bool fallback = false, blocked = false;
    std::shared_ptr<shortcuts::Capture> capture;
    shortcuts::Delivery delivered;

    bool ownsInput() const {
        HWND root = GetAncestor(hwnd,GA_ROOT);
        return !blocked && input && GetFocus()==input && IsChild(hwnd,input) && IsWindowVisible(input) &&
               IsWindowEnabled(input) && root && root==GetForegroundWindow() &&
               !IsIconic(root) && cutout==std::array<int,5>{};
    }
    void stopKeys() {
        if (capture) {
            capture->cancel();
            capture.reset();
        }
        delivered.release(keyboard.Get());
    }
    void updateKeys() {
        if (!ownsInput()) {
            stopKeys();
            fallback = false;
            return;
        }
        if (capture) {
            if (capture->live()) return;
            fallback = capture->unavailable.load();
            capture.reset();
        }
        if (delivered.release(keyboard.Get()) && !fallback) {
            capture = shortcuts::Capture::start(input,hwnd);
            fallback = !capture;
        }
    }
    void dispatchKeys() {
        const auto owner = capture;
        if (!owner || delivered.sending) return;
        if (!owner->live()) {
            fallback = owner->unavailable.load();
            stopKeys();
            return;
        }
        shortcuts::Stroke key{};
        while (owner==capture && owner->pop(key)) {
            if (!owner->live() || !ownsInput()) {
                stopKeys();
                return;
            }
            if (!delivered.send(keyboard.Get(),key)) {
                fallback = true;
                stopKeys();
                return;
            }
            if (owner!=capture) delivered.release(keyboard.Get());
        }
    }
    // mstscax runs IHWindowClass on its own thread. Never subclass that HWND
    // or call COM from it. WinEvent callbacks run on the registering UI thread.
    static void CALLBACK onFocus(HWINEVENTHOOK hook,DWORD,HWND,LONG,LONG,DWORD,DWORD) {
        if (visible && visible->focusEvents==hook) visible->updateKeys();
    }
    static LRESULT CALLBACK hostProc(HWND window,UINT msg,WPARAM w,LPARAM l,
                                      UINT_PTR id,DWORD_PTR ref) {
        auto d = reinterpret_cast<Desktop*>(ref);
        if (msg==shortcuts::Capture::ready && window==d->hwnd) {
            d->dispatchKeys();
            return 0;
        }
        if (msg==WM_ACTIVATE && LOWORD(w)==WA_INACTIVE) {
            d->stopKeys();
            d->fallback = false;
        }
        if (msg==WM_NCDESTROY) {
            d->stopKeys();
            RemoveWindowSubclass(window,hostProc,id);
        }
        return DefSubclassProc(window,msg,w,l);
    }
    void watchInput(HWND next) {
        if (input==next) return;
        const auto id = reinterpret_cast<UINT_PTR>(this);
        HWND root = GetAncestor(hwnd,GA_ROOT);
        if (input) {
            if (focusEvents) UnhookWinEvent(focusEvents);
            focusEvents = nullptr;
            RemoveWindowSubclass(hwnd,hostProc,id);
            RemoveWindowSubclass(root,hostProc,id);
            if (visible==this) visible = nullptr;
        }
        input = nullptr;
        stopKeys();
        fallback = false;
        if (next && SetWindowSubclass(hwnd,hostProc,id,id)) {
            if (visible && visible!=this) visible->watchInput(nullptr);
            visible = this;
            input = next;
            SetWindowSubclass(root,hostProc,id,id);
            focusEvents = SetWinEventHook(EVENT_OBJECT_FOCUS,EVENT_OBJECT_FOCUS,nullptr,
                onFocus,GetCurrentProcessId(),0,WINEVENT_OUTOFCONTEXT);
        }
    }
    ~Desktop() {
        watchInput(nullptr);
        keyboard.Reset();
        if (client) client->Disconnect();
        if (hwnd && IsWindow(hwnd)) DestroyWindow(hwnd);
        client.Reset();
        host.Reset();
        if (ole) OleUninitialize();
    }
};

struct Text {
    BSTR value;
    explicit Text(const wchar_t* text) : value(SysAllocString(text)) {}
    ~Text() {
        if (value) SecureZeroMemory(value, SysStringByteLen(value));
        SysFreeString(value);
    }
};
#define CHECK(call) do { HRESULT result = (call); if (FAILED(result)) return result; } while (0)

extern "C" HRESULT sm_create(HWND parent, Desktop** out) {
    auto d = std::unique_ptr<Desktop>(new(std::nothrow) Desktop());
    if (!d) return E_OUTOFMEMORY;
    CHECK(OleInitialize(nullptr));
    d->ole = true;
    static HMODULE atl = LoadLibraryExW(L"atl.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!atl) return E_NOINTERFACE;
    using Attach = HRESULT(WINAPI*)(IUnknown*, HWND, IUnknown**);
    auto attach = reinterpret_cast<Attach>(GetProcAddress(atl,"AtlAxAttachControl"));
    if (!attach) return E_NOINTERFACE;
    CHECK(CoCreateInstance(rdp::CLSID_MsRdpClient10NotSafeForScripting,nullptr,
              CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&d->client)));
    CHECK(d->client.As(&d->keyboard));
    // Keep Wry's paint area intact under Tauri's transparent resize handles.
    // WebView2 already clips siblings, so put the control beside it inside
    // Wry instead of applying WS_CLIPSIBLINGS to the whole browser container.
    HWND web = FindWindowExW(parent,nullptr,L"WRY_WEBVIEW",nullptr);
    if (!web) return E_HANDLE;
    d->hwnd = CreateWindowExW(0,L"STATIC",L"",WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                            0,0,800,600,web,nullptr,GetModuleHandleW(nullptr),nullptr);
    if (!d->hwnd) return E_FAIL;
    CHECK(attach(d->client.Get(),d->hwnd,&d->host));
    *out = d.release();
    return S_OK;
}

static HRESULT configure(Desktop* d,const wchar_t* server,int port,const wchar_t* domain,
                             const wchar_t* user,const wchar_t* password,int w,int h) {
    Text name(server),login(user),group(domain),secret(password);
    if (!name.value || !login.value || !group.value || !secret.value) return E_OUTOFMEMORY;
    CHECK(d->client->put_Server(name.value));
    CHECK(d->client->put_UserName(login.value));
    if (*domain) CHECK(d->client->put_Domain(group.value));
    CHECK(d->client->put_DesktopWidth(w));
    CHECK(d->client->put_DesktopHeight(h));
    ComPtr<rdp::IMsRdpClientAdvancedSettings8> settings;
    CHECK(d->client->get_AdvancedSettings9(&settings));
    ComPtr<rdp::IMsRdpClientSecuredSettings> secured;
    CHECK(d->client->get_SecuredSettings2(&secured));
    if (!secured) return E_NOINTERFACE;
    CHECK(secured->put_KeyboardHookMode(1));
    // Leave non-Win accelerators and the fallback path with mstscax.
    CHECK(settings->put_AcceleratorPassthrough(1));
    CHECK(settings->put_EnableWindowsKey(1));
    CHECK(settings->put_allowBackgroundInput(0));
    CHECK(settings->put_GrabFocusOnConnect(VARIANT_FALSE));
    CHECK(settings->put_RDPPort(port));
    CHECK(settings->put_SmartSizing(VARIANT_TRUE));
    CHECK(settings->put_EnableAutoReconnect(VARIANT_FALSE));
    CHECK(settings->put_EnableCredSspSupport(VARIANT_TRUE));
    CHECK(settings->put_AuthenticationLevel(2));
    CHECK(settings->put_RedirectClipboard(VARIANT_FALSE));
    CHECK(settings->put_RedirectDrives(VARIANT_FALSE));
    if (*password) CHECK(settings->put_ClearTextPassword(secret.value));
    return S_OK;
}
extern "C" HRESULT sm_connect(Desktop* d,const wchar_t* server,int port,const wchar_t* domain,
                             const wchar_t* user,const wchar_t* password,int w,int h,bool followWindow) {
    CHECK(configure(d,server,port,domain,user,password,w,h));
    d->display.follow = followWindow;
    d->display.width = w;
    d->display.height = h;
    return d->client->Connect();
}

// Only non-modal menus use a native cutout.
static HRESULT clipMenu(Desktop* d,int w,int h,const int* clip) {
    std::array<int,5> next{};
    if (clip) std::copy_n(clip,5,next.begin());
    if (next==d->cutout && (!clip || (d->clipSize.cx==w && d->clipSize.cy==h)))
        return S_OK;
    RECT bounds{0,0,w,h}, menu{next[0],next[1],next[2],next[3]}, overlap{};
    HRGN region = nullptr;
    if (IntersectRect(&overlap,&bounds,&menu)) {
        if (menu.right == LONG_MAX || menu.bottom == LONG_MAX) return E_INVALIDARG;
        region = CreateRectRgnIndirect(&bounds);
        int r = std::clamp(next[4],0,128);
        HRGN hole = r ? CreateRoundRectRgn(menu.left,menu.top,menu.right+1,menu.bottom+1,2*r,2*r)
                      : CreateRectRgnIndirect(&menu);
        bool ok = region && hole && CombineRgn(region,region,hole,RGN_DIFF)!=ERROR;
        if (hole) DeleteObject(hole);
        if (!ok) {
            if (region) DeleteObject(region);
            return E_FAIL;
        }
    }
    if (!SetWindowRgn(d->hwnd,region,TRUE)) {
        if (region) DeleteObject(region);
        return E_FAIL;
    }
    d->cutout = next;
    d->clipSize = {w,h};
    return S_OK;
}

static void releaseInput(Desktop* d) {
    d->blocked = true;
    d->watchInput(nullptr);
    HWND host = d->hwnd;
    HWND focus = GetFocus();
    if (focus && (focus==host || IsChild(host,focus)))
        SetFocus(GetAncestor(host,GA_ROOT));
}

// Prefer mstscax's keyboard target over its scrollbars and display containers.
// Older versions may expose a different window hierarchy.
static HWND inputSurface(HWND host) {
    HWND input = nullptr;
    EnumChildWindows(host,[](HWND child,LPARAM value)->BOOL {
        WCHAR name[64]{};
        if (GetClassNameW(child,name,64) && !lstrcmpiW(name,L"IHWindowClass") &&
            IsWindowVisible(child) && IsWindowEnabled(child)) {
            *reinterpret_cast<HWND*>(value) = child;
            return FALSE;
        }
        return TRUE;
    },reinterpret_cast<LPARAM>(&input));
    return input;
}

static void focusSurface(Desktop* d,HWND preferred = nullptr) {
    HWND host = d->hwnd;
    HWND surface = preferred ? preferred : GetWindow(host,GW_CHILD);
    if (!surface || !IsWindowVisible(surface) || !IsWindowEnabled(surface) ||
        d->cutout != std::array<int,5>{} ||
        (preferred ? GetFocus()==preferred : IsChild(host,GetFocus()))) return;
    SetFocus(surface);
}

extern "C" int sm_state(Desktop* d, bool focus, bool* focused) {
    *focused = false;
    short status = 0;
    if (FAILED(d->client->get_Connected(&status))) status = -1;
    if (status == 1 && (GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE)) {
        HWND root = GetAncestor(d->hwnd,GA_ROOT);
        bool available = !d->blocked && root && root==GetForegroundWindow() && !IsIconic(root);
        HWND input = d->blocked ? nullptr : inputSurface(d->hwnd);
        if (focus && available) focusSurface(d,input);
        // If a version lacks an identifiable input surface, keep native
        // mstscax routing. Never intercept for a generic child or dialog.
        d->watchInput(input);
        d->updateKeys();
        *focused = d->ownsInput();
        d->display.apply(d->client.Get(),GetTickCount64());
    } else d->watchInput(nullptr);
    return status;
}

// One frame per modal, from this control's client area only. The browser
// composites the dialog, shadow and ::backdrop together over the frame.
using FrameVisitor = void (*)(int,int,const BYTE*,void*);
extern "C" void sm_preview(Desktop* d,FrameVisitor visit,void* context) {
    RECT rect{};
    HWND host = d->hwnd;
    if (!(GetWindowLongW(host,GWL_STYLE) & WS_VISIBLE) ||
        !GetClientRect(host,&rect)) return;
    if (rect.right<=0 || rect.bottom<=0) return;
    releaseInput(d);
    // A connection can be opened directly from the + menu.
    if (d->cutout != std::array<int,5>{}) {
        if (FAILED(clipMenu(d,rect.right,rect.bottom,nullptr))) return;
        RedrawWindow(host,nullptr,nullptr,RDW_INVALIDATE|RDW_ALLCHILDREN|RDW_UPDATENOW);
    }
    // Bound transient bitmap and IPC memory on very large or spanned displays.
    int w = rect.right, h = rect.bottom;
    while (w>8192 || h>8192 || w*h>4096*2160) {
        w = std::max(1,w/2);
        h = std::max(1,h/2);
    }
    // Omit DCX_CLIPCHILDREN so the ActiveX surface is included.
    HDC source = GetDCEx(host,nullptr,DCX_CACHE);
    if (!source) return;
    BITMAPINFO info{};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    void* bits = nullptr;
    HBITMAP bitmap = CreateDIBSection(source,&info,DIB_RGB_COLORS,&bits,nullptr,0);
    HDC buffer = CreateCompatibleDC(source);
    HGDIOBJ old = buffer && bitmap ? SelectObject(buffer,bitmap) : nullptr;
    if (old && (w!=rect.right || h!=rect.bottom)) {
        SetStretchBltMode(buffer,HALFTONE);
        SetBrushOrgEx(buffer,0,0,nullptr);
    }
    if (old && StretchBlt(buffer,0,0,w,h,source,0,0,rect.right,rect.bottom,SRCCOPY) && GdiFlush()) {
        auto rgba = static_cast<BYTE*>(bits);
        for (int i=0; i<w*h*4; i+=4) {
            std::swap(rgba[i],rgba[i+2]);
            rgba[i+3] = 255;
        }
        visit(w,h,rgba,context);
    }
    if (old) SelectObject(buffer,old);
    if (buffer) DeleteDC(buffer);
    if (bitmap) DeleteObject(bitmap);
    ReleaseDC(host,source);
}

extern "C" HRESULT sm_rect(Desktop* d,int x,int y,int w,int h,const int* clip = nullptr) {
    HWND host = d->hwnd;
    if (!IsWindow(host)) return E_HANDLE;
    bool shown = (GetWindowLongW(host,GWL_STYLE) & WS_VISIBLE) != 0;
    if (w<=0 || h<=0) {
        // Wry's container would focus its first child (currently RDP).
        // Its top-level focus handler moves focus to the WebView2 controller.
        releaseInput(d);
        if (shown) ShowWindow(host,SW_HIDE);
        return S_OK;
    }
    if (clip) releaseInput(d);
    CHECK(clipMenu(d,w,h,clip));
    d->blocked = clip!=nullptr;
    d->display.resize(w,h,GetTickCount64());
    // Polling also repairs z-order changes without repainting stable frames.
    RECT current{};
    if (shown && !GetWindow(host,GW_HWNDPREV) && GetWindowRect(host,&current)) {
        MapWindowPoints(nullptr,GetParent(host),reinterpret_cast<POINT*>(&current),2);
        if (current.left==x && current.top==y &&
            current.right-x==w && current.bottom-y==h) return S_OK;
    }
    if (!SetWindowPos(host,HWND_TOP,x,y,w,h,SWP_NOACTIVATE|SWP_SHOWWINDOW))
        return E_FAIL;
    // When restoring, paint the live child before the browser drops the
    // backing canvas. Ordinary resize and steady-state polls stay asynchronous.
    RedrawWindow(host,nullptr,nullptr,RDW_INVALIDATE|RDW_ALLCHILDREN|(shown?0:RDW_UPDATENOW));
    return S_OK;
}
extern "C" void sm_release(Desktop* d) { delete d; }

#include "rdp_keys_test.h"
extern "C" bool sm_probe_shortcuts() { return probeShortcuts(); }

extern "C" HRESULT sm_probe(HWND parent){
    DisplaySize plan;
    plan.resize(800,600,0);
    if (plan.due) return E_FAIL;
    plan.follow = true;
    plan.resize(861,550,100);
    plan.resize(861,550,250);
    if (plan.width!=860 || plan.height!=550 || plan.due!=300) return E_FAIL;
    plan.resize(0,0,270);
    if (plan.due!=300) return E_FAIL;
    plan.resize(900,610,275);
    if (plan.due!=475) return E_FAIL;
    Desktop* d = nullptr;
    HRESULT result = sm_create(parent,&d);
    if (d) {
        result = configure(d,L"localhost",3389,L"domain",L"user",L"test-only",1280,720);
        ComPtr<rdp::IMsRdpClientSecuredSettings> secured;
        LONG hook = 0;
        if (FAILED(d->client->get_SecuredSettings2(&secured)) || !secured ||
            FAILED(secured->get_KeyboardHookMode(&hook)) || hook!=1) result=E_FAIL;
        ComPtr<rdp::IMsRdpClientAdvancedSettings8> keys;
        LONG pass=0,windows=0,background=1;
        VARIANT_BOOL grab=VARIANT_TRUE;
        if (FAILED(d->client->get_AdvancedSettings9(&keys)) || !keys ||
            FAILED(keys->get_AcceleratorPassthrough(&pass)) || !pass ||
            FAILED(keys->get_EnableWindowsKey(&windows)) || !windows ||
            FAILED(keys->get_allowBackgroundInput(&background)) || background ||
            FAILED(keys->get_GrabFocusOnConnect(&grab)) || grab) result=E_FAIL;
        HWND web = FindWindowExW(parent,nullptr,L"WRY_WEBVIEW",nullptr);
        HWND browser = GetWindow(web,GW_CHILD);
        if (!web || GetParent(d->hwnd)!=web || (GetWindowLongW(web,GWL_STYLE) & WS_CLIPSIBLINGS) ||
            !browser || !(GetWindowLongW(browser,GWL_STYLE) & WS_CLIPSIBLINGS)) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,640,480))) result=E_FAIL;
        ShowWindow(parent,SW_SHOWNOACTIVATE);
        RECT frame{}, view{};
        for (BOOL active : {FALSE,TRUE}) {
            SendMessageW(parent,WM_NCACTIVATE,active,0);
            SendMessageW(parent,WM_NCPAINT,1,0);
            if (!GetWindowRect(parent,&frame) || !GetWindowRect(web,&view) ||
                !EqualRect(&frame,&view)) result=E_FAIL;
            // Equal rectangles alone miss the four strips clipped out by
            // TAURI_DRAG_RESIZE_BORDERS. Check the actual paintable region.
            HWND renderer = browser;
            while (HWND child = GetWindow(renderer,GW_CHILD)) renderer = child;
            HDC dc = GetDC(renderer);
            RECT bounds{};
            if (!dc || !GetClientRect(renderer,&bounds) ||
                !PtVisible(dc,0,bounds.bottom/2) || !PtVisible(dc,bounds.right-1,bounds.bottom/2) ||
                !PtVisible(dc,bounds.right/2,0) || !PtVisible(dc,bounds.right/2,bounds.bottom-1) ||
                PtVisible(dc,50,60)) result=E_FAIL;
            if (dc) ReleaseDC(renderer,dc);
        }
        int menu[] = {30,-20,520,200,9};
        if (FAILED(sm_rect(d,20,40,640,480,menu))) result=E_FAIL;
        HRGN hit = CreateRectRgn(0,0,0,0);
        if (GetWindowRgn(d->hwnd,hit)!=COMPLEXREGION || PtInRegion(hit,42,12) ||
            PtInRegion(hit,30,0) || !PtInRegion(hit,30,199) || !PtInRegion(hit,519,199) ||
            PtInRegion(hit,260,199) || !PtInRegion(hit,260,200) ||
            !PtInRegion(hit,42,220) || !(GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE))
            result=E_FAIL;
        int addMenu[] = {424,6,634,180,14};
        if (FAILED(sm_rect(d,20,40,640,480,addMenu)) ||
            GetWindowRgn(d->hwnd,hit)==ERROR || !PtInRegion(hit,424,6) ||
            PtInRegion(hit,500,80) || !PtInRegion(hit,260,199) ||
            !(GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE)) result=E_FAIL;
        // Simulate a modal opening while the embedded control still owns focus.
        HWND surface = GetWindow(d->hwnd,GW_CHILD);
        SetFocus(surface);
        if (!surface || !IsChild(d->hwnd,GetFocus())) result=E_FAIL;
        sm_preview(d,[](int,int,const BYTE*,void*){},nullptr);
        if (GetWindowRgn(d->hwnd,hit)!=ERROR || IsChild(d->hwnd,GetFocus()) ||
            !IsWindowVisible(d->hwnd)) result=E_FAIL;
        // Check the actual child pixels after the menu has been repainted.
        HDC dc = GetDC(surface);
        if (SetPixel(dc,10,10,RGB(222,123,45))==CLR_INVALID) result=E_FAIL;
        ReleaseDC(surface,dc);
        bool captured = false;
        auto sample = [](int w,int h,const BYTE* pixels,void* flag) {
            if (w!=640 || h!=480) return;
            const BYTE* pixel = pixels+4*(10*w+10);
            *static_cast<bool*>(flag) = pixel[0]==222 && pixel[1]==123 && pixel[2]==45 && pixel[3]==255;
        };
        sm_preview(d,sample,&captured);
        if (!captured || !IsWindowVisible(d->hwnd)) result=E_FAIL;
        if (FAILED(sm_rect(d,0,0,0,0)) || IsChild(d->hwnd,GetFocus()) ||
            (GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE)) result=E_FAIL;
        if (GetFocus()!=browser && !IsChild(browser,GetFocus())) result=E_FAIL;
        captured = false;
        sm_preview(d,sample,&captured);
        if (captured) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,720,510,menu)) ||
            GetWindowRgn(d->hwnd,hit)==ERROR || !PtInRegion(hit,710,500)) result=E_FAIL;
        focusSurface(d);
        if (IsChild(d->hwnd,GetFocus())) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,720,510)) || GetWindowRgn(d->hwnd,hit)!=ERROR)
            result=E_FAIL;
        DeleteObject(hit);
        focusSurface(d);
        if (!IsChild(d->hwnd,GetFocus())) result=E_FAIL;
        if (FAILED(sm_rect(d,0,0,0,0)) || IsChild(d->hwnd,GetFocus()) ||
            (GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE)) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,720,510))) result=E_FAIL;
        SetWindowPos(browser,HWND_TOP,0,0,0,0,SWP_NOACTIVATE|SWP_NOMOVE|SWP_NOSIZE);
        if (FAILED(sm_rect(d,20,40,720,510)) || GetTopWindow(web)!=d->hwnd)
            result=E_FAIL;
        RECT rect{};
        surface = GetWindow(d->hwnd,GW_CHILD);
        if (!surface || !(GetWindowLongW(surface,GWL_STYLE) & WS_VISIBLE) ||
            !GetClientRect(surface,&rect) || rect.right!=720 || rect.bottom!=510)
            result=E_FAIL;
        sm_release(d);
        ShowWindow(parent,SW_HIDE);
    }
    return result;
}
