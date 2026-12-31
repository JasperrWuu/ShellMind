#pragma once
#include "rdp_keys.h"

// Exercise the router and FIFO synchronously. No hook, worker, window or RDP session.
static bool probeShortcuts() {
    using namespace shortcuts;
    struct Keyboard {
        int calls = 0;
        std::array<LONG,4> sequence{};
        bool fail = false;
        HRESULT SendKeys(LONG count, VARIANT_BOOL* up, LONG* data) {
            if (fail || count!=1 || calls>=4) return E_FAIL;
            sequence[calls++] = *up==VARIANT_TRUE ? -*data : *data;
            return S_OK;
        }
    } keyboard;
    Delivery sent;
    if (!sent.release(&keyboard) || keyboard.calls ||
        !sent.send(&keyboard,{VK_LWIN,0x15b,false}) ||
        !sent.send(&keyboard,{'R',0x13,false})) return false;
    keyboard.fail = true;
    if (sent.release(&keyboard) || sent.send(&keyboard,{VK_RWIN,0x15c,false})) return false;
    keyboard.fail = false;
    if (!sent.release(&keyboard) || !sent.release(&keyboard) ||
        keyboard.sequence!=std::array<LONG,4>{0x15b,0x13,-0x13,-0x15b}) return false;

    Capture c(nullptr), other(nullptr);
    Stroke s{};
    auto key = [&](DWORD vk, DWORD scan = 0, DWORD flags = 0) {
        KBDLLHOOKSTRUCT k{vk,scan,flags,0,0};
        return c.chord.route(k,[&](Stroke stroke) { return c.push(stroke); });
    };
    auto take = [&](DWORD vk, DWORD scan, bool release=false) {
        return c.pop(s) && s.vk==vk && s.scan==scan && s.up==release;
    };
    constexpr DWORD up = LLKHF_UP, injected = LLKHF_INJECTED;
    if (key('A',0x1e) || key('A',0x1e,up) || key(VK_LWIN,0,injected) ||
        key(VK_RWIN,0,up) || c.pop(s)) return false;

    for (DWORD win : {VK_LWIN,VK_RWIN}) {
        // A key already down on entry, including its repeats, stays local.
        (win==VK_LWIN ? c.chord.localLeft : c.chord.localRight) = true;
        if (key(win) || key('R',0x13) || key(win,0,up) || c.pop(s)) return false;
        const DWORD down = win==VK_LWIN ? 0x15b : 0x15c;
        if (!key(win) || !key(win,0,up) || !take(win,down) ||
            !take(win,down,true) || c.pop(s)) return false;
        if (!key(win) || !key(win) || key(win,0,up|injected) || !key(win,0,up) ||
            !take(win,down) || !take(win,down,true) || c.pop(s)) return false;
    }
    if (!key(VK_LWIN) || !key(VK_RWIN) || !key(VK_LWIN,0,up) ||
        !key(VK_RIGHT,0x4d,LLKHF_EXTENDED) || !key(VK_RIGHT,0,up) || !key(VK_RWIN,0,up) ||
        !take(VK_LWIN,0x15b) || !take(VK_RWIN,0x15c) || !take(VK_LWIN,0x15b,true) ||
        !take(VK_RIGHT,0x14d) || !take(VK_RIGHT,0x14d,true) || !take(VK_RWIN,0x15c,true))
        return false;

    for (DWORD letter : {'R','E'}) {
        const DWORD scan = letter=='R' ? 0x13 : 0x12;
        for (bool winFirst : {false,true}) {
            if (!key(VK_LWIN) || key(letter,scan,injected) || key(VK_PACKET,scan) ||
                !key(letter,scan) || !key(letter,scan) || !take(VK_LWIN,0x15b) ||
                !take(letter,scan) || !take(letter,scan)) return false;
            auto releaseWin = [&] { return key(VK_LWIN,0,up) && take(VK_LWIN,0x15b,true); };
            auto releaseLetter = [&] { return key(letter,0,up) && take(letter,scan,true); };
            if (winFirst ? (!releaseWin() || !releaseLetter()) : (!releaseLetter() || !releaseWin()))
                return false;
            if (key(letter,scan) || c.pop(s)) return false;
        }
    }

    // Full queues must neither swallow a failed down nor forget a failed up.
    if (!other.push({VK_RWIN,0x15c,false})) return false;
    for (unsigned round = 0; round < 8; ++round) {
        if (round%2 && (!key(VK_LWIN) || !take(VK_LWIN,0x15b))) return false;
        for (unsigned i = 0; i < c.fifo.size(); ++i)
            if (!c.push({static_cast<BYTE>(i+round),0x13,false})) return false;
        if (key(VK_LWIN,0,round%2 ? up : 0)) return false;
        for (unsigned i = 0; i < c.fifo.size(); ++i)
            if (!take(i+round,0x13)) return false;
        if (round%2) {
            if (!key(VK_LWIN,0,up) || !take(VK_LWIN,0x15b,true)) return false;
        } else if (key(VK_LWIN,0,up)) return false;
        if (c.pop(s)) return false;
    }
    return other.pop(s) && s.vk==VK_RWIN && !other.pop(s);
}
