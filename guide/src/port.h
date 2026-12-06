// What the Guide asks of the system, with one signature for both systems it runs on (port.cpp): Windows (Win32, as FH2MPGuide.dll
// has always done it, in the game and in Encore's dash) and Linux (POSIX, Encore's dash). Paths and small files, a millisecond clock,
// the local time, threads, and comparing names. The chat link's sockets are chatlink.cpp's own.
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

// A file's path as the system names files: UTF-16 on Windows, bytes (UTF-8) on Linux. GUIDE_PATH_FMT prints one with printf.
#ifdef _WIN32
typedef std::wstring GuidePath;
#define GUIDE_PATH_FMT "%ls"
#else
typedef std::string GuidePath;
#define GUIDE_PATH_FMT "%s"
#endif

// rel (folders apart with '/') under dir: "dir\data\bin\x.txt" on Windows, "dir/data/bin/x.txt" on Linux.
GuidePath path_in(const GuidePath& dir, const char* rel);

// A file open for reading that others may write, replace or delete meanwhile (Windows: shared for reading, writing and deleting).
struct GuideFile;
GuideFile* file_open(const GuidePath& path);  // null when it cannot be opened
uint64_t file_size(GuideFile* f);              // Windows: GetFileSize's 32 bits, as the Guide always read it
// When the file was last written, and the system's clock now, in 100 ns ticks since 1601 (Windows' FILETIME; Linux: its seconds on the
// same scale); 0 when it is not known.
uint64_t file_written(GuideFile* f);
uint64_t system_ticks();
// Up to n bytes into buf (fewer only at the file's end); false on an error.
bool file_read(GuideFile* f, void* buf, size_t n, size_t* got);
void file_close(GuideFile* f);
// Replaces the file's contents with text (made when it is not there); false when it could not be opened (last_error says why).
bool file_write(const GuidePath& path, const std::string& text);
// The system's last error code: GetLastError on Windows, errno on Linux.
unsigned long last_error();

// Milliseconds from a moment of the system's (Windows: GetTickCount64; Linux: the monotonic clock). Only differences mean anything.
uint64_t tick_ms();

// This computer's local time now, or `ago` seconds before now.
struct LocalTime {
    int year, month, day;  // month 1..12, day 1..31
    int hour, minute;      // 0..23, 0..59
};
LocalTime local_time(int64_t ago = 0);

uint32_t process_id();

// fn on a thread of its own, for the life of the process (the network worker). Nothing when the system would not start one.
void thread_run(void (*fn)());
// The same, kept: a handle that thread_wait takes (the chat link's thread), or null when it did not start.
void* thread_start(void (*fn)());
// Waits up to ms for that thread to end.
void thread_wait(void* t, unsigned ms);

// Two names in the order the Guide lists them: ASCII letters alike in either case (Windows' _stricmp, Linux' strcasecmp).
int names_cmp(const char* a, const char* b);
// The capital of a letter of the Guide's keyboard (c below 0x10000), others as they are: Windows' CharUpperBuffW; on Linux the
// keyboard's own letters (ASCII, Latin-1 and Latin Extended-A), which need no locale.
uint32_t letter_upper(uint32_t c);
