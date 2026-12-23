/* Image/network libraries are loaded only by an artwork job. No GUI dependencies. */
#define _GNU_SOURCE
#include <curl/curl.h>
#include <png.h>
#include <turbojpeg.h>
#include <webp/decode.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define SIDE 86
#define MAX_DIM 4096
#define MAX_PIXELS (2048U * 2048U)

typedef int (*cancel_fn)(void *);
struct download {
    unsigned char *data;
    size_t len, capacity;
    cancel_fn cancelled;
    void *context;
};

/* libcurl's asynchronous DNS resolver may outlive an easy handle. Initialize
 * lazily once and retain the library for the process lifetime, as required by
 * its global cleanup/unloading contract. Each easy handle is still destroyed. */
static pthread_once_t curl_once = PTHREAD_ONCE_INIT;
static void *curl_lib;
static CURL *(*easy_init)(void);
static CURLcode (*easy_setopt)(CURL *, CURLoption, ...);
static CURLcode (*easy_perform)(CURL *);
static CURLcode (*easy_getinfo)(CURL *, CURLINFO, ...);
static void (*easy_cleanup)(CURL *);

static void setup_curl(void) {
    curl_lib = dlopen("libcurl.so.4", RTLD_NOW | RTLD_LOCAL | RTLD_NODELETE);
    if (!curl_lib) return;
    CURLcode (*global_init)(long) = dlsym(curl_lib, "curl_global_init");
    easy_init = dlsym(curl_lib, "curl_easy_init");
    easy_setopt = dlsym(curl_lib, "curl_easy_setopt");
    easy_perform = dlsym(curl_lib, "curl_easy_perform");
    easy_getinfo = dlsym(curl_lib, "curl_easy_getinfo");
    easy_cleanup = dlsym(curl_lib, "curl_easy_cleanup");
    if (!global_init || !easy_init || !easy_setopt || !easy_perform ||
        !easy_getinfo || !easy_cleanup || global_init(CURL_GLOBAL_DEFAULT) != CURLE_OK)
        easy_init = NULL;
}

static size_t receive(char *ptr, size_t size, size_t count, void *ctx) {
    struct download *d = ctx;
    if (d->cancelled(d->context) || (size && count > SIZE_MAX / size)) return 0;
    size_t n = size * count;
    if (n > d->capacity - d->len) return 0;
    memcpy(d->data + d->len, ptr, n);
    d->len += n;
    return n;
}
static int progress(void *ctx, curl_off_t total, curl_off_t now, curl_off_t ut, curl_off_t un) {
    (void)now; (void)ut; (void)un;
    struct download *d = ctx;
    return d->cancelled(d->context) || (total > 0 && (uint64_t)total > d->capacity);
}

size_t tf_art_fetch(const char *url, unsigned char *data, size_t capacity,
                    cancel_fn cancelled, void *context) {
    if (cancelled(context)) return 0;
    pthread_once(&curl_once, setup_curl);
    if (!easy_init) return 0;
    CURL *curl = easy_init();
    if (!curl) return 0;
    struct download d = {data, 0, capacity, cancelled, context};
    size_t result = 0;
#define SET(option, value) if (easy_setopt(curl, option, value) != CURLE_OK) goto done
    SET(CURLOPT_URL, url);
    SET(CURLOPT_PROTOCOLS_STR, "http,https");
    SET(CURLOPT_REDIR_PROTOCOLS_STR, "http,https");
    SET(CURLOPT_DISALLOW_USERNAME_IN_URL, 1L);
    SET(CURLOPT_NETRC, (long)CURL_NETRC_IGNORED);
    SET(CURLOPT_FOLLOWLOCATION, 1L);
    SET(CURLOPT_MAXREDIRS, 3L);
    SET(CURLOPT_CONNECTTIMEOUT_MS, 2000L);
    SET(CURLOPT_TIMEOUT_MS, 6000L);
    SET(CURLOPT_NOSIGNAL, 1L);
    SET(CURLOPT_FAILONERROR, 1L);
    SET(CURLOPT_SSL_VERIFYPEER, 1L);
    SET(CURLOPT_SSL_VERIFYHOST, 2L);
    SET(CURLOPT_MAXFILESIZE_LARGE, (curl_off_t)capacity);
    SET(CURLOPT_WRITEFUNCTION, receive);
    SET(CURLOPT_WRITEDATA, &d);
    SET(CURLOPT_NOPROGRESS, 0L);
    SET(CURLOPT_XFERINFOFUNCTION, progress);
    SET(CURLOPT_XFERINFODATA, &d);
    long status = 0;
    if (easy_perform(curl) == CURLE_OK &&
        easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status) == CURLE_OK &&
        status >= 200 && status < 300 && !cancelled(context))
        result = d.len;
done:
    easy_cleanup(curl);
    return result;
#undef SET
}

static int valid_size(int w, int h) {
    return w > 0 && h > 0 && w <= MAX_DIM && h <= MAX_DIM &&
           (uint64_t)w * (uint64_t)h <= MAX_PIXELS;
}

/* Return a small, centered, aspect-preserving ARGB thumbnail. Transparent
 * letterboxing lets the existing record-sleeve background show through. */
static void thumbnail(const unsigned char *rgba, int w, int h, uint32_t *out) {
    int dw = SIDE, dh = SIDE;
    if (w >= h) dh = (h * SIDE + w / 2) / w;
    else dw = (w * SIDE + h / 2) / h;
    if (dw < 1) dw = 1;
    if (dh < 1) dh = 1;
    memset(out, 0, SIDE * SIDE * sizeof(*out));
    for (int y = 0; y < dh; y++) for (int x = 0; x < dw; x++) {
        /* Center sampling is bounded and keeps thin images visible. */
        int sx = (2 * x + 1) * w / (2 * dw);
        int sy = (2 * y + 1) * h / (2 * dh);
        const unsigned char *p = rgba + ((size_t)sy * w + sx) * 4;
        out[((SIDE - dh) / 2 + y) * SIDE + (SIDE - dw) / 2 + x] =
            (uint32_t)p[3] << 24 | (uint32_t)p[0] << 16 | (uint32_t)p[1] << 8 | p[2];
    }
}

static int decode_png(const unsigned char *data, size_t len, uint32_t *out) {
    void *lib = dlopen("libpng16.so.16", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
    int (*begin)(png_imagep, png_const_voidp, size_t) = dlsym(lib, "png_image_begin_read_from_memory");
    int (*finish)(png_imagep, png_const_colorp, void *, png_int_32, void *) = dlsym(lib, "png_image_finish_read");
    void (*release)(png_imagep) = dlsym(lib, "png_image_free");
    int ok = 0;
    png_image image = {0};
    image.version = PNG_IMAGE_VERSION;
    if (begin && finish && release && begin(&image, data, len) &&
        image.width <= MAX_DIM && image.height <= MAX_DIM && valid_size(image.width, image.height)) {
        image.format = PNG_FORMAT_RGBA;
        unsigned char *pixels = malloc(PNG_IMAGE_SIZE(image));
        if (pixels && finish(&image, NULL, pixels, 0, NULL)) {
            thumbnail(pixels, image.width, image.height, out);
            ok = 1;
        }
        free(pixels);
    }
    if (release) release(&image);
    dlclose(lib);
    return ok;
}

static int decode_jpeg(const unsigned char *data, size_t len, uint32_t *out) {
    void *lib = dlopen("libturbojpeg.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
    tjhandle (*init)(void) = dlsym(lib, "tjInitDecompress");
    int (*header)(tjhandle, const unsigned char *, unsigned long, int *, int *, int *, int *) = dlsym(lib, "tjDecompressHeader3");
    int (*decode)(tjhandle, const unsigned char *, unsigned long, unsigned char *, int, int, int, int, int) = dlsym(lib, "tjDecompress2");
    int (*destroy)(tjhandle) = dlsym(lib, "tjDestroy");
    int ok = 0, w = 0, h = 0, subsampling, colorspace;
    tjhandle handle = init && header && decode && destroy ? init() : NULL;
    if (handle && header(handle, data, len, &w, &h, &subsampling, &colorspace) == 0 &&
        valid_size(w, h)) {
        unsigned char *pixels = malloc((size_t)w * h * 4);
        if (pixels && decode(handle, data, len, pixels, w, w * 4, h, TJPF_RGBA, TJFLAG_STOPONWARNING) == 0) {
            thumbnail(pixels, w, h, out);
            ok = 1;
        }
        free(pixels);
    }
    if (handle) destroy(handle);
    dlclose(lib);
    return ok;
}

static int decode_webp(const unsigned char *data, size_t len, uint32_t *out) {
    void *lib = dlopen("libwebp.so.7", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
    int (*info)(const uint8_t *, size_t, int *, int *) = dlsym(lib, "WebPGetInfo");
    uint8_t *(*decode)(const uint8_t *, size_t, uint8_t *, size_t, int) = dlsym(lib, "WebPDecodeRGBAInto");
    int w = 0, h = 0, ok = 0;
    if (info && decode && info(data, len, &w, &h) && valid_size(w, h)) {
        size_t bytes = (size_t)w * h * 4;
        unsigned char *pixels = malloc(bytes);
        if (pixels && decode(data, len, pixels, bytes, w * 4)) {
            thumbnail(pixels, w, h, out);
            ok = 1;
        }
        free(pixels);
    }
    dlclose(lib);
    return ok;
}

int tf_art_decode(const unsigned char *data, size_t len, uint32_t *out) {
    if (len >= 8 && !memcmp(data, "\x89PNG\r\n\x1a\n", 8))
        return decode_png(data, len, out);
    if (len >= 3 && data[0] == 0xff && data[1] == 0xd8 && data[2] == 0xff)
        return decode_jpeg(data, len, out);
    if (len >= 12 && !memcmp(data, "RIFF", 4) && !memcmp(data + 8, "WEBP", 4))
        return decode_webp(data, len, out);
    return 0;
}
