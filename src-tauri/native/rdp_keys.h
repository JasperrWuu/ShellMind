#pragma once
#include <windows.h>
#include <array>
#include <atomic>
#include <memory>
#include <thread>

namespace shortcuts {

// The hook only owns chords that started with a physical Windows key in the
// focused desktop. Keep the letter on the same FIFO even if Win is let go first.
struct Stroke {
    BYTE vk;
    WORD scan; // scan byte plus the extended flag
    bool up;
};

// Only keys successfully sent to this control need a release on handoff.
// A failed release stays pending for the next attempt, never a different tab.
struct Delivery {
    std::array<WORD,256> down{};
    bool sending = false;

    template<class Keyboard>
    bool send(Keyboard* keyboard, Stroke key) {
        if (sending) return false;
        VARIANT_BOOL up = key.up ? VARIANT_TRUE : VARIANT_FALSE;
        // mstscax accepts the scan byte plus bit 8 for E0. In loopback a
        // WM_KEYUP lParam returned S_OK but sent no Win release on the wire.
        LONG data = key.scan;
        sending = true;
        HRESULT result = keyboard->SendKeys(1,&up,&data);
        sending = false;
        if (FAILED(result)) return false;
        down[key.vk] = key.up ? 0 : key.scan;
        return true;
    }
    template<class Keyboard>
    bool release(Keyboard* keyboard) {
        if (sending) return false;
        bool done = true;
        auto lift = [&](BYTE vk) {
            if (down[vk] && !send(keyboard,{vk,down[vk],true})) done = false;
        };
        for (unsigned i=0;i<down.size();++i)
            if (i!=VK_LWIN && i!=VK_RWIN) lift(static_cast<BYTE>(i));
        lift(VK_LWIN);
        lift(VK_RWIN);
        return done;
    }
};

struct Chord {
    std::array<WORD,256> held{};
    bool localLeft = false, localRight = false;

    bool interested(DWORD vk) const {
        return vk < held.size() && (vk==VK_LWIN || vk==VK_RWIN ||
               held[VK_LWIN] || held[VK_RWIN] || held[vk]);
    }

    template<class Enqueue>
    bool route(const KBDLLHOOKSTRUCT& k, Enqueue enqueue) {
        if ((k.flags & LLKHF_INJECTED) || !interested(k.vkCode)) return false;
        const auto vk = static_cast<BYTE>(k.vkCode);
        const bool up = (k.flags & LLKHF_UP) != 0;
        const bool win = vk==VK_LWIN || vk==VK_RWIN;
        if (win) {
            bool& local = vk==VK_LWIN ? localLeft : localRight;
            if (local) {
                if (up) local = false;
                return false;
            }
        }
        WORD& prior = held[vk];
        if (!prior && (up || (!win && !held[VK_LWIN] && !held[VK_RWIN]))) return false;
        if (prior && win && !up) return true; // autorepeat must not toggle Start
        WORD scan = prior;
        if (!scan) {
            if (win) scan = vk==VK_LWIN ? 0x15b : 0x15c;
            else {
                if (!k.scanCode || k.scanCode>0xff || vk==VK_PACKET) return false;
                scan = static_cast<WORD>(k.scanCode | ((k.flags & LLKHF_EXTENDED) ? 0x100 : 0));
            }
        }
        if (!enqueue(Stroke{vk,scan,up})) return false;
        prior = up ? 0 : scan;
        return true;
    }
};

// One queue per focus lifetime. Posted messages carry no input or pointers.
// Only the UI thread can drain it and call the apartment-bound ActiveX control.
struct Capture {
    static constexpr UINT ready = WM_APP + 0x392;
    const HWND input, host;
    const HWND root;
    HANDLE stop = CreateEventW(nullptr,TRUE,FALSE,nullptr);
    std::atomic<bool> unavailable{false};
    std::array<Stroke,128> fifo{};
    std::atomic<unsigned> head{0}, tail{0};
    Chord chord;
    inline static thread_local Capture* current = nullptr;

    explicit Capture(HWND window, HWND owner = nullptr)
        : input(window), host(owner), root(GetAncestor(window,GA_ROOT)) {}
    ~Capture() { if (stop) CloseHandle(stop); }
    bool live() const { return stop && WaitForSingleObject(stop,0)==WAIT_TIMEOUT; }
    void cancel() { SetEvent(stop); }

    bool push(Stroke key) {
        const unsigned pos = tail.load(std::memory_order_relaxed);
        if (pos-head.load(std::memory_order_acquire)==fifo.size()) return false;
        fifo[pos%fifo.size()] = key;
        tail.store(pos+1,std::memory_order_release);
        return true;
    }
    bool pop(Stroke& key) {
        const unsigned pos = head.load(std::memory_order_relaxed);
        if (pos==tail.load(std::memory_order_acquire)) return false;
        key = fifo[pos%fifo.size()];
        head.store(pos+1,std::memory_order_release);
        return true;
    }
    static LRESULT CALLBACK filter(int code,WPARAM msg,LPARAM data) {
        Capture* c = current;
        if (code==HC_ACTION && c) {
            const auto& k = *reinterpret_cast<const KBDLLHOOKSTRUCT*>(data);
            if (!(k.flags & LLKHF_INJECTED) && c->chord.interested(k.vkCode) && c->live()) {
                GUITHREADINFO gui{sizeof(gui)};
                if (GetForegroundWindow()!=c->root || !GetGUIThreadInfo(0,&gui) ||
                    gui.hwndFocus!=c->input) {
                    c->cancel();
                    PostMessageW(c->host,ready,0,0);
                } else if (c->chord.route(k,[c](Stroke key) {
                    if (c->push(key) && PostMessageW(c->host,ready,0,0)) return true;
                    c->cancel(); // fall back to the control on queue failure
                    return false;
                })) return 1;
            }
        }
        return CallNextHookEx(nullptr,code,msg,data);
    }
    void run() {
        current = this;
        MSG msg{};
        PeekMessageW(&msg,nullptr,0,0,PM_NOREMOVE);
        chord.localLeft = GetAsyncKeyState(VK_LWIN)<0;
        chord.localRight = GetAsyncKeyState(VK_RWIN)<0;
        HHOOK hook = live() ? SetWindowsHookExW(WH_KEYBOARD_LL,filter,GetModuleHandleW(nullptr),0)
                            : nullptr;
        if (hook) {
            while (MsgWaitForMultipleObjects(1,&stop,FALSE,INFINITE,QS_ALLINPUT)==WAIT_OBJECT_0+1)
                while (PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)) DispatchMessageW(&msg);
            UnhookWindowsHookEx(hook);
        } else unavailable = true;
        cancel();
        current = nullptr;
    }
    static std::shared_ptr<Capture> start(HWND input, HWND host) {
        try {
            auto c = std::make_shared<Capture>(input,host);
            if (!c->stop) return {};
            // Never wait for a hook chain on the window thread. The worker has
            // no references to Desktop, COM, or a subsequent focus lifetime.
            std::thread([c] { c->run(); }).detach();
            return c;
        } catch (const std::exception&) {
            return {};
        }
    }
};

} // namespace shortcuts
