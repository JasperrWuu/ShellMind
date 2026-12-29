#define NOMINMAX
#include <windows.h>
#include <ocidl.h>
#include <wrl/client.h>
#import "mstscax.dll" raw_interfaces_only named_guids no_smart_pointers rename_namespace("rdp")
#include <algorithm>
#include <memory>
#include <array>
#include <oleauto.h>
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
    std::array<int,10> cutouts{};
    SIZE clipSize{};
    DisplaySize display;
    ComPtr<IUnknown> host;
    ComPtr<rdp::IMsRdpClient10> client;
    bool ole = false;
    ~Desktop() {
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
    // Wry fills the entire client area. Its paint region must exclude the
    // RDP sibling above it, including after WebView2 repaints or resizes.
    HWND web = FindWindowExW(parent,nullptr,L"WRY_WEBVIEW",nullptr);
    if (web) {
        LONG style = GetWindowLongW(web,GWL_STYLE);
        if (!(style & WS_CLIPSIBLINGS) &&
            !SetWindowLongW(web,GWL_STYLE,style | WS_CLIPSIBLINGS)) return E_FAIL;
    }
    d->hwnd = CreateWindowExW(0,L"STATIC",L"",WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                            0,0,800,600,parent,nullptr,GetModuleHandleW(nullptr),nullptr);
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
extern "C" int sm_state(Desktop* d) {
    short status = 0;
    if (FAILED(d->client->get_Connected(&status))) return -1;
    if (status == 1 && (GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE))
        d->display.apply(d->client.Get(),GetTickCount64());
    return status;
}

// Subtract the dialog and any dropdown separately. A bounding rectangle
// would blank the remote pixels between them.
static HRESULT clipMenu(Desktop* d,int w,int h,const int* clip,const int* popup) {
    std::array<int,10> next{};
    if (clip) std::copy_n(clip,5,next.begin());
    if (popup) std::copy_n(popup,5,next.begin()+5);
    if (next==d->cutouts && ((!clip && !popup) || (d->clipSize.cx==w && d->clipSize.cy==h)))
        return S_OK;
    RECT bounds{0,0,w,h};
    HRGN region = nullptr;
    for (auto box : {clip,popup}) {
        if (!box) continue;
        RECT menu{box[0],box[1],box[2],box[3]}, overlap{};
        if (!IntersectRect(&overlap,&bounds,&menu)) continue;
        if (menu.right == LONG_MAX || menu.bottom == LONG_MAX) {
            if (region) DeleteObject(region);
            return E_INVALIDARG;
        }
        if (!region) region = CreateRectRgnIndirect(&bounds);
        int r = std::clamp(box[4],0,128);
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
    d->cutouts = next;
    d->clipSize = {w,h};
    return S_OK;
}

extern "C" HRESULT sm_rect(Desktop* d,int x,int y,int w,int h,const int* clip = nullptr,
                           const int* popup = nullptr,bool modal = false) {
    HWND host = d->hwnd;
    if (!IsWindow(host)) return E_HANDLE;
    bool shown = (GetWindowLongW(host,GWL_STYLE) & WS_VISIBLE) != 0;
    if (modal || w<=0 || h<=0) {
        // Disabling a parent HWND does not remove keyboard focus from a
        // focused ActiveX child. Hand it back only if this desktop owns it.
        HWND focus = GetFocus();
        if (focus && (focus==host || IsChild(host,focus)))
            SetFocus(FindWindowExW(GetParent(host),nullptr,L"WRY_WEBVIEW",nullptr));
    }
    if (w<=0 || h<=0) {
        if (shown) ShowWindow(host,SW_HIDE);
        return S_OK;
    }
    CHECK(clipMenu(d,w,h,clip,popup));
    if (!!IsWindowEnabled(host) == modal) EnableWindow(host,!modal);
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
    RedrawWindow(host,nullptr,nullptr,RDW_INVALIDATE|RDW_ALLCHILDREN);
    return S_OK;
}
extern "C" void sm_release(Desktop* d) { delete d; }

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
        HWND web = FindWindowExW(parent,nullptr,L"WRY_WEBVIEW",nullptr);
        if (!web || !(GetWindowLongW(web,GWL_STYLE) & WS_CLIPSIBLINGS)) result=E_FAIL;
        RECT frame{}, view{};
        for (BOOL active : {FALSE,TRUE}) {
            SendMessageW(parent,WM_NCACTIVATE,active,0);
            SendMessageW(parent,WM_NCPAINT,1,0);
            if (!GetWindowRect(parent,&frame) || !GetWindowRect(web,&view) ||
                !EqualRect(&frame,&view)) result=E_FAIL;
        }
        if (FAILED(sm_rect(d,20,40,640,480))) result=E_FAIL;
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
        int dialog[] = {80,80,360,340,12};
        // Simulate a modal opening while the embedded control still owns focus.
        HWND surface = GetWindow(d->hwnd,GW_CHILD);
        SetFocus(surface);
        if (!surface || !IsChild(d->hwnd,GetFocus())) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,640,480,dialog,addMenu,true)) ||
            GetWindowRgn(d->hwnd,hit)==ERROR || PtInRegion(hit,100,100) ||
            PtInRegion(hit,500,80) || !PtInRegion(hit,395,100) || IsWindowEnabled(d->hwnd))
            result=E_FAIL;
        if (GetFocus()!=web && !IsChild(web,GetFocus())) result=E_FAIL;
        // During a transition only the floating dropdown may still have a box.
        if (FAILED(sm_rect(d,20,40,640,480,nullptr,addMenu,true)) ||
            FAILED(sm_rect(d,20,40,720,510,nullptr,addMenu,true)) ||
            GetWindowRgn(d->hwnd,hit)==ERROR || PtInRegion(hit,500,80) ||
            !PtInRegion(hit,710,500)) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,720,510,menu)) || !IsWindowEnabled(d->hwnd) ||
            GetWindowRgn(d->hwnd,hit)==ERROR || !PtInRegion(hit,710,500)) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,720,510)) || GetWindowRgn(d->hwnd,hit)!=ERROR)
            result=E_FAIL;
        DeleteObject(hit);
        SetFocus(surface);
        if (FAILED(sm_rect(d,0,0,0,0)) || IsChild(d->hwnd,GetFocus()) ||
            (GetWindowLongW(d->hwnd,GWL_STYLE) & WS_VISIBLE)) result=E_FAIL;
        if (FAILED(sm_rect(d,20,40,720,510))) result=E_FAIL;
        SetWindowPos(web,HWND_TOP,0,0,0,0,SWP_NOACTIVATE|SWP_NOMOVE|SWP_NOSIZE);
        if (FAILED(sm_rect(d,20,40,720,510)) || GetTopWindow(parent)!=d->hwnd)
            result=E_FAIL;
        RECT rect{};
        surface = GetWindow(d->hwnd,GW_CHILD);
        if (!surface || !(GetWindowLongW(surface,GWL_STYLE) & WS_VISIBLE) ||
            !GetClientRect(surface,&rect) || rect.right!=720 || rect.bottom!=510)
            result=E_FAIL;
        sm_release(d);
    }
    return result;
}
