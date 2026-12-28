#include <windows.h>
#include <ocidl.h>
#include <wrl/client.h>
#import "mstscax.dll" raw_interfaces_only named_guids no_smart_pointers rename_namespace("rdp")
#include <memory>
#include <oleauto.h>
using Microsoft::WRL::ComPtr;

// Only called from the owning Win32 UI thread. Never expose COM to the webview.
struct Desktop {
    HWND hwnd = nullptr;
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
                             const wchar_t* user,const wchar_t* password,int w,int h) {
    CHECK(configure(d,server,port,domain,user,password,w,h));
    return d->client->Connect();
}
extern "C" int sm_state(Desktop* d) {
    short status = 0;
    return SUCCEEDED(d->client->get_Connected(&status)) ? status : -1;
}
extern "C" void sm_rect(Desktop* d,int x,int y,int w,int h) {
    if (w<=0 || h<=0) { ShowWindow(d->hwnd,SW_HIDE); return; }
    SetWindowPos(d->hwnd,HWND_TOP,x,y,w,h,SWP_NOACTIVATE|SWP_SHOWWINDOW);
}
extern "C" void sm_release(Desktop* d) { delete d; }

extern "C" HRESULT sm_probe(){
    HWND parent = CreateWindowExW(0,L"STATIC",L"",WS_POPUP,0,0,800,600,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    Desktop* d = nullptr;
    HRESULT result = sm_create(parent,&d);
    if (d) {
        result = configure(d,L"localhost",3389,L"domain",L"user",L"test-only",1280,720);
        sm_rect(d,0,0,640,480);
        RECT rect = {};
        if (!GetClientRect(d->hwnd,&rect) || rect.right!=640 || rect.bottom!=480) result=E_FAIL;
        sm_rect(d,0,0,0,0);
        sm_release(d);
    }
    DestroyWindow(parent);
    return result;
}
