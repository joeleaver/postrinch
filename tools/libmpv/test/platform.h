/* What the harness asks of the system: Linux's way and Windows'. Paths are
 * UTF-8 in both, as in mpv's API. */
#ifndef PLATFORM_H
#define PLATFORM_H

static int harness(int argc, char **argv);

#ifdef _WIN32
#include <windows.h>

static wchar_t *wide(const char *text)
{
    int n = MultiByteToWideChar(CP_UTF8, 0, text, -1, NULL, 0);
    wchar_t *out = calloc(n, sizeof(*out));
    MultiByteToWideChar(CP_UTF8, 0, text, -1, out, n);
    return out;
}

static char *narrow(const wchar_t *text)
{
    int n = WideCharToMultiByte(CP_UTF8, 0, text, -1, NULL, 0, NULL, NULL);
    char *out = calloc(n, 1);
    WideCharToMultiByte(CP_UTF8, 0, text, -1, out, n, NULL, NULL);
    return out;
}

/* Only Windows' own folder is searched for what the library needs. */
static void *library_open(const char *path)
{
    return LoadLibraryExW(wide(path), NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
}

static const char *library_error(void)
{
    static char text[40];
    snprintf(text, sizeof(text), "LoadLibraryExW: error %lu", GetLastError());
    return text;
}

static void *library_find(void *library, const char *name)
{
    return (void *)GetProcAddress(library, name);
}

static double now(void)
{
    LARGE_INTEGER count, per_second;
    QueryPerformanceCounter(&count);
    QueryPerformanceFrequency(&per_second);
    return (double)count.QuadPart / per_second.QuadPart;
}

static FILE *file_read(const char *path) { return _wfopen(wide(path), L"rb"); }
static void pause_briefly(void) { Sleep(100); }
static void file_delete(const char *path) { DeleteFileW(wide(path)); }

static const char *file_temporary(void)
{
    wchar_t folder[MAX_PATH + 1], path[MAX_PATH + 1];
    if (!GetTempPathW(MAX_PATH, folder) || !GetTempFileNameW(folder, L"mpv", 0, path))
        return NULL;
    return narrow(path);
}

/* A crash is an exit status here, never a dialog that waits for someone. */
int wmain(int argc, wchar_t **argv)
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    /* The UCRT has no line buffering: every line at once instead. */
    setvbuf(stdout, NULL, _IONBF, 0);
    char **utf8 = calloc(argc + 1, sizeof(*utf8));
    for (int i = 0; i < argc; i++)
        utf8[i] = narrow(argv[i]);
    return harness(argc, utf8);
}

#else
#include <dlfcn.h>
#include <time.h>
#include <unistd.h>

static void *library_open(const char *path) { return dlopen(path, RTLD_NOW | RTLD_LOCAL); }
static const char *library_error(void) { return dlerror(); }
static void *library_find(void *library, const char *name) { return dlsym(library, name); }

static double now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static FILE *file_read(const char *path) { return fopen(path, "rb"); }
static void pause_briefly(void) { usleep(100000); }
static void file_delete(const char *path) { unlink(path); }

static const char *file_temporary(void)
{
    static char path[] = "/tmp/harness-XXXXXX";
    int fd = mkstemp(path);
    if (fd < 0)
        return NULL;
    close(fd);
    return path;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    return harness(argc, argv);
}
#endif
#endif
