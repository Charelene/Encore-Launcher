// A stand-in for another program's dxgi.dll beside the game (player log 2026-11-22): loaded first by its name, it hands each call on to
// DXGI's own in the system folder, so the process has two modules named dxgi.dll. build.sh chaintest puts it beside a copy of
// swapchain-test.exe in build/proxy/, where every case of that test must hold as well. Direct3D 12 asks dxgi.dll for the factory makers.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

static FARPROC real(const char* name) {
    wchar_t path[MAX_PATH];
    UINT n = GetSystemDirectoryW(path, MAX_PATH - 10);
    lstrcpyW(path + n, L"\\dxgi.dll");
    HMODULE dxgi = LoadLibraryW(path);
    return dxgi ? GetProcAddress(dxgi, name) : nullptr;
}

extern "C" __declspec(dllexport) HRESULT WINAPI CreateDXGIFactory(REFIID riid, void** out) {
    auto f = (HRESULT(WINAPI*)(REFIID, void**))real("CreateDXGIFactory");
    return f ? f(riid, out) : E_FAIL;
}
extern "C" __declspec(dllexport) HRESULT WINAPI CreateDXGIFactory1(REFIID riid, void** out) {
    auto f = (HRESULT(WINAPI*)(REFIID, void**))real("CreateDXGIFactory1");
    return f ? f(riid, out) : E_FAIL;
}
extern "C" __declspec(dllexport) HRESULT WINAPI CreateDXGIFactory2(UINT flags, REFIID riid, void** out) {
    auto f = (HRESULT(WINAPI*)(UINT, REFIID, void**))real("CreateDXGIFactory2");
    return f ? f(flags, riid, out) : E_FAIL;
}
extern "C" __declspec(dllexport) HRESULT WINAPI DXGIGetDebugInterface1(UINT flags, REFIID riid, void** out) {
    auto f = (HRESULT(WINAPI*)(UINT, REFIID, void**))real("DXGIGetDebugInterface1");
    return f ? f(flags, riid, out) : E_NOINTERFACE;
}
