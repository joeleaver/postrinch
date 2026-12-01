/* PulseAudio's client library, loaded when mpv first opens a sound device.
 *
 * Linked in place of libpulse, so that libmpv.so.2 loads on a computer
 * without libpulse.so.0: there, pa_threaded_mainloop_new() fails as it does
 * when out of memory, mpv finds no sound output and plays the picture.
 *
 * Every function but that one is a jump through a slot. A slot answers 0
 * until the library is loaded; all are filled together, or none is. The jump
 * leaves the arguments where the caller put them, so it needs no signatures.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stddef.h>
#include <pulse/thread-mainloop.h>

#if !defined(__x86_64__) || !defined(__linux__)
#error "pulse_lazy.c is written for x86_64 Linux"
#endif

static void *absent(void)
{
    return NULL;
}

#define PA(name)                                                        \
    static void *slot_##name __attribute__((used)) = (void *)absent;    \
    __asm__(".text\n.globl " #name "\n.type " #name ", @function\n"     \
            #name ":\n\tendbr64\n\tjmp *slot_" #name "(%rip)\n"         \
            ".size " #name ", . - " #name "\n");
#include "pulse_symbols.h"
#undef PA

static struct { const char *name; void **slot; } slots[] = {
#define PA(name) { #name, &slot_##name },
#include "pulse_symbols.h"
#undef PA
};
enum { COUNT = sizeof(slots) / sizeof(slots[0]) };

static pa_threaded_mainloop *(*mainloop_new)(void);
static pthread_once_t once = PTHREAD_ONCE_INIT;

static void load(void)
{
    void *found[COUNT];
    void *lib = dlopen("libpulse.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib)
        return;
    void *make = dlsym(lib, "pa_threaded_mainloop_new");
    for (size_t i = 0; i < COUNT; i++) {
        found[i] = dlsym(lib, slots[i].name);
        if (!found[i])
            make = NULL;
    }
    if (!make) {
        dlclose(lib);
        return;
    }
    for (size_t i = 0; i < COUNT; i++)
        *slots[i].slot = found[i];
    mainloop_new = (pa_threaded_mainloop *(*)(void))make;
}

pa_threaded_mainloop *pa_threaded_mainloop_new(void)
{
    pthread_once(&once, load);
    return mainloop_new ? mainloop_new() : NULL;
}
