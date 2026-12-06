// port.h: Win32 on Windows (the calls FH2MPGuide.dll has always made), POSIX on Linux (Encore's dash).
#include "port.h"

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstring>

GuidePath path_in(const GuidePath& dir, const char* rel) {
    GuidePath p = dir + L"\\";
    for (const char* c = rel; *c; c++) p += *c == '/' ? L'\\' : wchar_t(*c);
    return p;
}

GuideFile* file_open(const GuidePath& path) {
    HANDLE f = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    return f == INVALID_HANDLE_VALUE ? nullptr : (GuideFile*)f;
}

uint64_t file_size(GuideFile* f) { return GetFileSize((HANDLE)f, nullptr); }

uint64_t file_written(GuideFile* f) {
    FILETIME w;
    if (!GetFileTime((HANDLE)f, nullptr, nullptr, &w)) return 0;
    return (uint64_t(w.dwHighDateTime) << 32) | w.dwLowDateTime;
}

uint64_t system_ticks() {
    FILETIME n;
    GetSystemTimeAsFileTime(&n);
    return (uint64_t(n.dwHighDateTime) << 32) | n.dwLowDateTime;
}

bool file_read(GuideFile* f, void* buf, size_t n, size_t* got) {
    DWORD g = 0;
    bool ok = ReadFile((HANDLE)f, buf, DWORD(n), &g, nullptr) != 0;
    *got = g;
    return ok;
}

void file_close(GuideFile* f) { CloseHandle((HANDLE)f); }

bool file_write(const GuidePath& path, const std::string& text) {
    HANDLE f = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD put = 0;
    WriteFile(f, text.data(), DWORD(text.size()), &put, nullptr);
    CloseHandle(f);
    return true;
}

unsigned long last_error() { return GetLastError(); }

uint64_t tick_ms() { return GetTickCount64(); }

LocalTime local_time(int64_t ago) {
    SYSTEMTIME st;
    GetLocalTime(&st);
    if (ago) {
        FILETIME ft;
        SystemTimeToFileTime(&st, &ft);
        ULARGE_INTEGER u;
        u.LowPart = ft.dwLowDateTime, u.HighPart = ft.dwHighDateTime;
        u.QuadPart -= ULONGLONG(ago) * 10000000ULL;
        ft.dwLowDateTime = u.LowPart, ft.dwHighDateTime = u.HighPart;
        FileTimeToSystemTime(&ft, &st);
    }
    return LocalTime{st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute};
}

uint32_t process_id() { return GetCurrentProcessId(); }

namespace {
DWORD WINAPI thread_main(LPVOID fn) {
    reinterpret_cast<void (*)()>(fn)();
    return 0;
}
}  // namespace

void thread_run(void (*fn)()) { CloseHandle(CreateThread(nullptr, 0, thread_main, reinterpret_cast<LPVOID>(fn), 0, nullptr)); }

void* thread_start(void (*fn)()) { return CreateThread(nullptr, 0, thread_main, reinterpret_cast<LPVOID>(fn), 0, nullptr); }

void thread_wait(void* t, unsigned ms) { WaitForSingleObject((HANDLE)t, ms); }

int names_cmp(const char* a, const char* b) { return _stricmp(a, b); }

uint32_t letter_upper(uint32_t c) {
    wchar_t w = wchar_t(c);
    CharUpperBuffW(&w, 1);
    return w;
}

#else  // Linux
#include <errno.h>
#include <fcntl.h>
#include <strings.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include <chrono>
#include <condition_variable>
#include <mutex>
#include <thread>

GuidePath path_in(const GuidePath& dir, const char* rel) { return dir + "/" + rel; }

// a descriptor, kept one up so that null is none
GuideFile* file_open(const GuidePath& path) {
    int fd = open(path.c_str(), O_RDONLY | O_CLOEXEC);
    return fd < 0 ? nullptr : (GuideFile*)(intptr_t(fd) + 1);
}

static int fd_of(GuideFile* f) { return int(intptr_t(f) - 1); }

uint64_t file_size(GuideFile* f) {
    struct stat st;
    return fstat(fd_of(f), &st) == 0 && st.st_size > 0 ? uint64_t(st.st_size) : 0;
}

static const uint64_t EPOCH_TICKS = 116444736000000000ull;  // 1970-01-01 in ticks since 1601

uint64_t file_written(GuideFile* f) {
    struct stat st;
    if (fstat(fd_of(f), &st) != 0 || st.st_mtime < 0) return 0;
    return EPOCH_TICKS + uint64_t(st.st_mtime) * 10000000ull;
}

uint64_t system_ticks() {
    time_t t = time(nullptr);
    return t < 0 ? 0 : EPOCH_TICKS + uint64_t(t) * 10000000ull;
}

bool file_read(GuideFile* f, void* buf, size_t n, size_t* got) {
    *got = 0;
    while (*got < n) {
        ssize_t r = read(fd_of(f), (char*)buf + *got, n - *got);
        if (r < 0 && errno == EINTR) continue;
        if (r < 0) return false;
        if (r == 0) break;
        *got += size_t(r);
    }
    return true;
}

void file_close(GuideFile* f) { close(fd_of(f)); }

bool file_write(const GuidePath& path, const std::string& text) {
    int fd = open(path.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0666);
    if (fd < 0) return false;
    for (size_t at = 0; at < text.size();) {
        ssize_t r = write(fd, text.data() + at, text.size() - at);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) break;
        at += size_t(r);
    }
    int e = errno;
    close(fd);
    errno = e;
    return true;
}

unsigned long last_error() { return (unsigned long)errno; }

uint64_t tick_ms() {
    return uint64_t(std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
}

LocalTime local_time(int64_t ago) {
    time_t t = time(nullptr) - time_t(ago);
    struct tm lt {};
    if (!localtime_r(&t, &lt)) return LocalTime{1970, 1, 1, 0, 0};
    return LocalTime{lt.tm_year + 1900, lt.tm_mon + 1, lt.tm_mday, lt.tm_hour, lt.tm_min};
}

uint32_t process_id() { return uint32_t(getpid()); }

namespace {
// what thread_wait waits on; one per kept thread, for the life of the process (the thread may still be running when it is let go)
struct Kept {
    std::mutex mu;
    std::condition_variable cv;
    bool done = false;
};
}  // namespace

void thread_run(void (*fn)()) {
    try {
        std::thread(fn).detach();
    } catch (...) {
    }
}

void* thread_start(void (*fn)()) {
    Kept* k = new Kept;
    try {
        std::thread([k, fn] {
            fn();
            std::lock_guard<std::mutex> l(k->mu);
            k->done = true;
            k->cv.notify_all();
        }).detach();
    } catch (...) {
        delete k;
        return nullptr;
    }
    return k;
}

void thread_wait(void* t, unsigned ms) {
    Kept* k = (Kept*)t;
    std::unique_lock<std::mutex> l(k->mu);
    k->cv.wait_for(l, std::chrono::milliseconds(ms), [k] { return k->done; });
}

int names_cmp(const char* a, const char* b) { return strcasecmp(a, b); }

uint32_t letter_upper(uint32_t c) {
    if (c >= 'a' && c <= 'z') return c - 32;
    if (c >= 0xe0 && c <= 0xfe && c != 0xf7) return c - 32;  // à..þ (not ÷)
    if (c == 0xff) return 0x178;                              // ÿ
    // Latin Extended-A: pairs of capital and small, the capital first from Ā (0x100) to Ķ (0x136) and from Ŋ (0x14a) to Ŷ (0x176), the
    // small first (after the capital) from Ĺ (0x139) to Ň (0x147) and from Ź (0x179) to Ž (0x17d)
    if ((c >= 0x101 && c <= 0x137) || (c >= 0x14b && c <= 0x177)) return c & 1 ? c - 1 : c;
    if ((c >= 0x13a && c <= 0x148) || (c >= 0x17a && c <= 0x17e)) return c & 1 ? c : c - 1;
    return c;
}

#endif
