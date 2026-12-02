/* Loads the library as an app does (at run time, by path) and plays a file.
 *
 *   harness LIB load
 *   harness LIB picture FILE WIDTH HEIGHT lr|bt    red and blue halves
 *   harness LIB sound FILE                         a tone, by decoding it
 *   harness LIB text FILE                          subtitles change the picture
 *   harness LIB output FILE NAME[,NAME...]         the sound output chosen
 *   harness LIB refuse FILE                        the file must not open
 *   harness LIB protocols                          none of the network's
 *   harness LIB tone FILE SKIP                     a recording has the tone
 *   harness LIB locale NAME                        mpv needs LC_NUMERIC "C"
 *   harness LIB hold FILE SIGNAL                   plays, then keeps it open
 *                                                  until SIGNAL exists
 *
 * HARNESS_REFERENCES=yes lets a file name others: what `refuse` must refuse
 * would play otherwise.
 */
#include <locale.h>
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <mpv/client.h>
#include <mpv/render.h>

#include "platform.h"

#define API(X) \
    X(mpv_client_api_version) X(mpv_create) X(mpv_initialize) \
    X(mpv_terminate_destroy) X(mpv_set_option_string) X(mpv_command) \
    X(mpv_get_property) X(mpv_get_property_string) X(mpv_free) \
    X(mpv_wait_event) X(mpv_request_log_messages) X(mpv_render_context_create) \
    X(mpv_render_context_render) X(mpv_render_context_update) \
    X(mpv_render_context_free) X(mpv_error_string)
#define DECLARE(name) static __typeof__(name) *p_##name;
API(DECLARE)

static void fail(const char *format, ...)
{
    va_list args;
    va_start(args, format);
    fprintf(stderr, "FAIL: ");
    vfprintf(stderr, format, args);
    fputc('\n', stderr);
    exit(1);
}

static void load(const char *path)
{
    void *lib = library_open(path);
    if (!lib)
        fail("%s", library_error());
#define FIND(name) \
    if (!(p_##name = (__typeof__(p_##name))library_find(lib, #name))) \
        fail("no %s", #name);
    API(FIND)
}

struct player {
    mpv_handle *mpv;
    mpv_render_context *render;
    uint8_t *frame;
    int width, height;
};

static void set(struct player *p, const char *name, const char *value)
{
    int e = p_mpv_set_option_string(p->mpv, name, value);
    if (e < 0)
        fail("%s=%s: %s", name, value, p_mpv_error_string(e));
}

static void start(struct player *p)
{
    memset(p, 0, sizeof(*p));
    if (!(p->mpv = p_mpv_create()))
        fail("mpv_create");
    /* What rinch sets, and what keeps a stranger's file to itself
     * (joeleaver/rinch, issue 3116). Each must be an option of this build. */
    set(p, "vo", "libmpv");
    set(p, "hwdec", "auto");
    set(p, "keep-open", "yes");
    set(p, "config", "no");
    set(p, "input-default-bindings", "no");
    set(p, "sub-auto", "no");
    set(p, "audio-file-auto", "no");
    set(p, "cover-art-auto", "no");
    const char *references = getenv("HARNESS_REFERENCES");
    set(p, "access-references", references ? references : "no");
    set(p, "demuxer-lavf-o", "protocol_whitelist=file");
    set(p, "terminal", "no");
    /* These two need scripts, which this build has not. */
    printf("  load-scripts: %s, ytdl: %s\n",
           p_mpv_error_string(p_mpv_set_option_string(p->mpv, "load-scripts", "no")),
           p_mpv_error_string(p_mpv_set_option_string(p->mpv, "ytdl", "no")));
    p_mpv_request_log_messages(p->mpv, getenv("HARNESS_LOG") ? "v" : "error");
}

static void initialize(struct player *p)
{
    int e = p_mpv_initialize(p->mpv);
    if (e < 0)
        fail("mpv_initialize: %s", p_mpv_error_string(e));
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_API_TYPE, (void *)MPV_RENDER_API_TYPE_SW}, {0, NULL}};
    e = p_mpv_render_context_create(&p->render, p->mpv, params);
    if (e < 0)
        fail("mpv_render_context_create: %s", p_mpv_error_string(e));
}

static void play(struct player *p, const char *file)
{
    const char *command[] = {"loadfile", file, NULL};
    int e = p_mpv_command(p->mpv, command);
    if (e < 0)
        fail("loadfile: %s", p_mpv_error_string(e));
}

static double number(struct player *p, const char *name)
{
    double value = 0;
    p_mpv_get_property(p->mpv, name, MPV_FORMAT_DOUBLE, &value);
    return value;
}

static int flag(struct player *p, const char *name)
{
    int value = 0;
    p_mpv_get_property(p->mpv, name, MPV_FORMAT_FLAG, &value);
    return value;
}

/* Draws a new frame if there is one. Counts it, returns 1 if it was drawn. */
static int draw(struct player *p)
{
    if (!(p_mpv_render_context_update(p->render) & MPV_RENDER_UPDATE_FRAME))
        return 0;
    int w = (int)number(p, "dwidth"), h = (int)number(p, "dheight");
    if (w <= 0 || h <= 0)
        w = h = 16;
    if (w != p->width || h != p->height) {
        free(p->frame);
        p->frame = calloc((size_t)w * h, 4);
        p->width = w;
        p->height = h;
    }
    int size[2] = {w, h};
    size_t stride = (size_t)w * 4;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_SW_SIZE, size},
        {MPV_RENDER_PARAM_SW_FORMAT, "rgb0"},
        {MPV_RENDER_PARAM_SW_STRIDE, &stride},
        {MPV_RENDER_PARAM_SW_POINTER, p->frame},
        {0, NULL}};
    int e = p_mpv_render_context_render(p->render, params);
    if (e < 0)
        fail("mpv_render_context_render: %s", p_mpv_error_string(e));
    return 1;
}

/* Plays to the end (or for at most `seconds`); returns the frames drawn. */
static int run(struct player *p, double seconds, int *error)
{
    int frames = 0;
    *error = 0;
    for (double end = now() + seconds; now() < end;) {
        mpv_event *event = p_mpv_wait_event(p->mpv, 0.005);
        if (event->event_id == MPV_EVENT_LOG_MESSAGE) {
            mpv_event_log_message *m = event->data;
            printf("  [%s] %s", m->prefix, m->text);
        } else if (event->event_id == MPV_EVENT_END_FILE) {
            mpv_event_end_file *end = event->data;
            if (end->reason == MPV_END_FILE_REASON_ERROR)
                *error = end->error;
            break;
        }
        frames += draw(p);
        if (flag(p, "eof-reached"))
            break;
    }
    return frames;
}

static void stop(struct player *p)
{
    p_mpv_render_context_free(p->render);
    p_mpv_terminate_destroy(p->mpv);
    free(p->frame);
}

static void expect_color(struct player *p, int x, int y, int red)
{
    const uint8_t *c = p->frame + ((size_t)y * p->width + x) * 4;
    int ok = red ? c[0] > 200 && c[1] < 60 && c[2] < 60
                 : c[0] < 60 && c[1] < 60 && c[2] > 200;
    if (!ok)
        fail("pixel %d,%d is %d,%d,%d, not %s", x, y, c[0], c[1], c[2],
             red ? "red" : "blue");
}

static void picture(const char *file, int w, int h, const char *layout)
{
    struct player p;
    int error;
    start(&p);
    set(&p, "ao", "null");
    initialize(&p);
    play(&p, file);
    int frames = run(&p, 20, &error);
    if (error)
        fail("%s: %s", file, p_mpv_error_string(error));
    if (frames < 5)
        fail("%d frames drawn", frames);
    if (p.width != w || p.height != h)
        fail("%dx%d, not %dx%d", p.width, p.height, w, h);
    /* lr: red on the left, blue on the right. bt: blue on top. */
    int bt = !strcmp(layout, "bt");
    expect_color(&p, bt ? w / 2 : w / 4, bt ? h * 3 / 4 : h / 2, 1);
    expect_color(&p, bt ? w / 2 : w * 3 / 4, bt ? h / 4 : h / 2, 0);
    char *codec = p_mpv_get_property_string(p.mpv, "video-codec");
    printf("  %d frames, %dx%d, %s\n", frames, w, h, codec ? codec : "?");
    p_mpv_free(codec);
    stop(&p);
}

/* Measures a file of 16-bit samples at 48 kHz: loud, and crossing zero as
 * often as a 440 Hz tone does. Silence at either end is not counted, nor is
 * the first and last quarter of the rest: coders fade in and out. */
static void measure(const char *file, long skip)
{
    static int16_t samples[48000 * 30];
    FILE *f = file_read(file);
    if (!f || fseek(f, skip, SEEK_SET))
        fail("cannot read %s", file);
    size_t n = fread(samples, 2, sizeof(samples) / 2, f), first = 0;
    fclose(f);
    while (first < n && abs(samples[first]) < 100)
        first++;
    while (n > first && abs(samples[n - 1]) < 100)
        n--;
    size_t length = n - first;
    if (length < 24000)
        fail("%zu samples of sound", length);
    double square = 0;
    int crossings = 0;
    size_t from = first + length / 4, to = first + length * 3 / 4;
    for (size_t i = from; i < to; i++) {
        square += (double)samples[i] * samples[i];
        crossings += (samples[i] >= 0) != (samples[i + 1] >= 0);
    }
    double rms = sqrt(square / (to - from));
    double hertz = crossings / 2.0 / ((to - from) / 48000.0);
    printf("  %zu samples, rms %.0f, %.0f Hz\n", length, rms, hertz);
    if (rms < 500 || hertz < 430 || hertz > 450)
        fail("that is not the tone");
}

/* Decodes the sound to a WAV file and measures it. */
static void sound(const char *file)
{
    struct player p;
    int error;
    const char *wav = file_temporary();
    if (!wav)
        fail("no temporary file");
    start(&p);
    set(&p, "ao", "pcm");
    set(&p, "ao-pcm-file", wav);
    set(&p, "vid", "no");
    set(&p, "audio-format", "s16");
    set(&p, "audio-samplerate", "48000");
    set(&p, "audio-channels", "mono");
    initialize(&p);
    play(&p, file);
    run(&p, 20, &error);
    if (error)
        fail("%s: %s", file, p_mpv_error_string(error));
    stop(&p);
    /* The header is 44 or 68 bytes. */
    measure(wav, 68);
    file_delete(wav);
}

/* Light pixels of the last frame: red and blue have next to no green. */
static int light(const char *file, const char *sid)
{
    struct player p;
    int error, count = 0;
    start(&p);
    set(&p, "ao", "null");
    set(&p, "sid", sid);
    set(&p, "sub-scale", "4"); /* 180 lines high: else 9-pixel letters */
    initialize(&p);
    play(&p, file);
    run(&p, 20, &error);
    if (error || !p.frame)
        fail("%s: %s", file, p_mpv_error_string(error));
    for (int i = 0; i < p.width * p.height; i++)
        count += p.frame[i * 4 + 1] > 150;
    stop(&p);
    return count;
}

static void text(const char *file)
{
    int without = light(file, "no"), with = light(file, "1");
    if (without != 0 || with < 20)
        fail("%d light pixels without subtitles, %d with", without, with);
    printf("  %d light pixels of text\n", with);
}

/* Whether a name is one of a list separated by commas. */
static int listed(const char *name, const char *list)
{
    size_t n = strlen(name);
    for (const char *at = list; at; at = strchr(at, ',')) {
        at += *at == ',';
        if (!strncmp(at, name, n) && (at[n] == ',' || at[n] == 0))
            return 1;
    }
    return 0;
}

/* mpv chooses the sound output itself, as it does in the app. */
static void output(const char *file, const char *expected)
{
    struct player p;
    int error;
    start(&p);
    initialize(&p);
    play(&p, file);
    int frames = run(&p, 1.2, &error);
    char *ao = p_mpv_get_property_string(p.mpv, "current-ao");
    double position = number(&p, "time-pos");
    printf("  output %s, %d frames, at %.2f s\n", ao ? ao : "none", frames, position);
    if (error)
        fail("%s: %s", file, p_mpv_error_string(error));
    if (!listed(ao ? ao : "none", expected))
        fail("the sound output is %s, not %s", ao ? ao : "none", expected);
    if (frames < 5 || position < 0.2)
        fail("it does not play");
    run(&p, 20, &error);
    if (!flag(&p, "eof-reached"))
        fail("it does not reach the end");
    p_mpv_free(ao);
    stop(&p);
}

static void refuse(const char *file)
{
    struct player p;
    int error;
    start(&p);
    set(&p, "ao", "null");
    initialize(&p);
    play(&p, file);
    int frames = run(&p, 10, &error);
    if (!error || frames)
        fail("%s opened", file);
    printf("  refused: %s\n", p_mpv_error_string(error));
    stop(&p);
}

/* What ffmpeg and mpv can open. Any network needs one of these. */
static void protocols(void)
{
    static const char *const network[] = {"http", "https", "tcp", "tls", "udp",
        "rtp", "rtsp", "rtmp", "ftp", "sftp", "srt", "smb", "mms", "mmsh",
        "gopher", "unix", "hls", "ytdl"};
    struct player p;
    start(&p);
    initialize(&p);
    char *list = p_mpv_get_property_string(p.mpv, "protocol-list");
    printf("  protocols: %s\n", list ? list : "?");
    if (!list || !strstr(list, "file"))
        fail("no list of protocols");
    for (char *name = strtok(list, ","); name; name = strtok(NULL, ","))
        for (size_t i = 0; i < sizeof(network) / sizeof(network[0]); i++)
            if (!strcmp(name, network[i]))
                fail("it has the protocol %s", name);
    p_mpv_free(list);
    stop(&p);
}

static void numeric_locale(const char *name)
{
    if (!setlocale(LC_NUMERIC, name))
        fail("no locale %s", name);
    if (p_mpv_create())
        fail("mpv_create works with LC_NUMERIC %s", name);
    setlocale(LC_NUMERIC, "C");
    struct player p;
    start(&p);
    initialize(&p);
    stop(&p);
    printf("  NULL with %s, works with C\n", name);
}

/* The file stays open at its end (keep-open) until SIGNAL exists. */
static void hold(const char *file, const char *signal)
{
    struct player p;
    int error;
    start(&p);
    set(&p, "ao", "null");
    initialize(&p);
    play(&p, file);
    run(&p, 20, &error);
    if (error || !p.frame)
        fail("%s: %s", file, p_mpv_error_string(error));
    printf("held\n");
    fflush(stdout);
    FILE *f;
    for (int waited = 0; !(f = file_read(signal)); waited++) {
        if (waited > 600)
            fail("no %s after a minute", signal);
        pause_briefly();
    }
    fclose(f);
    stop(&p);
    printf("  closed\n");
}

static int harness(int argc, char **argv)
{
    if (argc < 3)
        fail("usage: harness LIB MODE ...");
    const char *mode = argv[2];
    load(argv[1]);
    if (!strcmp(mode, "load") && argc == 3) {
        unsigned long v = p_mpv_client_api_version();
        struct player p;
        start(&p);
        initialize(&p);
        printf("  client API %lu.%lu\n", v >> 16, v & 0xffff);
        stop(&p);
    } else if (!strcmp(mode, "picture") && argc == 7) {
        picture(argv[3], atoi(argv[4]), atoi(argv[5]), argv[6]);
    } else if (!strcmp(mode, "sound") && argc == 4) {
        sound(argv[3]);
    } else if (!strcmp(mode, "text") && argc == 4) {
        text(argv[3]);
    } else if (!strcmp(mode, "output") && argc == 5) {
        output(argv[3], argv[4]);
    } else if (!strcmp(mode, "refuse") && argc == 4) {
        refuse(argv[3]);
    } else if (!strcmp(mode, "protocols") && argc == 3) {
        protocols();
    } else if (!strcmp(mode, "tone") && argc == 5) {
        measure(argv[3], atol(argv[4]));
    } else if (!strcmp(mode, "locale") && argc == 4) {
        numeric_locale(argv[3]);
    } else if (!strcmp(mode, "hold") && argc == 5) {
        hold(argv[3], argv[4]);
    } else {
        fail("unknown mode %s", mode);
    }
    return 0;
}
