// PipeWire/SPA macros and callbacks. All callbacks run on the caller's loop.
#include <pipewire/pipewire.h>
#include <spa/param/audio/format-utils.h>
#include <strings.h>

struct capture {
    struct pw_loop *loop;
    struct pw_context *context;
    struct pw_core *core;
    struct pw_registry *registry;
    struct pw_stream *stream;
    struct spa_hook core_events, globals, events;
    int seq;
    char player[256], serial[32];
    uint32_t target, rate;
    bool failed;
    void *detector;
};

extern void rhythm_samples(void *, const float *, size_t, uint32_t);

static void process(void *data) {
    struct capture *c = data;
    struct pw_buffer *b;
    while ((b = pw_stream_dequeue_buffer(c->stream))) {
        struct spa_data *d = &b->buffer->datas[0];
        if (!c->failed && c->rate && d->data && d->chunk && d->chunk->offset < d->maxsize) {
            size_t n = SPA_MIN(d->chunk->size, d->maxsize - d->chunk->offset);
            const void *p = (const char *)d->data + d->chunk->offset;
            if ((uintptr_t)p % _Alignof(float) == 0)
                rhythm_samples(c->detector, p, n / sizeof(float), c->rate);
        }
        pw_stream_queue_buffer(c->stream, b);
    }
}

static void format(void *data, uint32_t id, const struct spa_pod *param) {
    struct capture *c = data;
    if (id != SPA_PARAM_Format) return;
    struct spa_audio_info_raw info = {0};
    c->rate = 0;
    if (param && spa_format_audio_raw_parse(param, &info) >= 0 &&
        info.format == SPA_AUDIO_FORMAT_F32 && info.channels == 1)
        c->rate = info.rate;
}

static void state(void *data, enum pw_stream_state old, enum pw_stream_state next, const char *error) {
    if (next == PW_STREAM_STATE_ERROR || next == PW_STREAM_STATE_UNCONNECTED)
        ((struct capture *)data)->failed = true;
}

static const struct pw_stream_events stream_events = {
    PW_VERSION_STREAM_EVENTS, .param_changed = format, .process = process, .state_changed = state
};

static void global(void *data, uint32_t id, uint32_t permissions, const char *type,
                   uint32_t version, const struct spa_dict *props) {
    struct capture *c = data;
    if (!props || strcmp(type, PW_TYPE_INTERFACE_Node)) return;
    const char *cls = spa_dict_lookup(props, PW_KEY_MEDIA_CLASS);
    if (!cls || strcmp(cls, "Stream/Output/Audio")) return;
    const char *app = spa_dict_lookup(props, PW_KEY_APP_NAME);
    const char *node = spa_dict_lookup(props, PW_KEY_NODE_NAME);
    const char *serial = spa_dict_lookup(props, PW_KEY_OBJECT_SERIAL);
    if (!serial || ((!app || strcasecmp(app,c->player)) && (!node || strcasecmp(node,c->player)))) return;
    // Refuse ambiguous matches, including multiple tabs of the same browser.
    if (c->serial[0]) { c->failed = true; return; }
    c->target = id;
    snprintf(c->serial, sizeof(c->serial), "%s", serial);
}

static void removed(void *data, uint32_t id) {
    struct capture *c = data;
    if (c->target == id) c->failed = true;
}

static void done(void *data, uint32_t id, int seq) {
    struct capture *c = data;
    if (id != PW_ID_CORE || seq != c->seq || c->failed || c->stream) return;
    if (!c->serial[0]) { c->failed = true; return; }
    // Bind by immutable serial, never by the default source or a reusable node ID.
    c->stream = pw_stream_new(c->core, "Thanatos rhythm", pw_properties_new(
        PW_KEY_TARGET_OBJECT, c->serial, PW_KEY_NODE_NAME,"thanatos-rhythm",
        PW_KEY_MEDIA_TYPE,"Audio", PW_KEY_MEDIA_CATEGORY,"Capture",
        PW_KEY_NODE_PASSIVE,"true", "node.dont-fallback","true", "node.dont-move","true",
        PW_KEY_STREAM_MONITOR,"true", NULL));
    if (!c->stream) { c->failed = true; return; }
    pw_stream_add_listener(c->stream, &c->events, &stream_events, c);
    uint8_t buf[512];
    struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(buf, sizeof(buf));
    struct spa_audio_info_raw info = { .format = SPA_AUDIO_FORMAT_F32, .channels = 1,
                                        .position = { SPA_AUDIO_CHANNEL_MONO } };
    const struct spa_pod *param = spa_format_audio_raw_build(&builder, SPA_PARAM_EnumFormat, &info);
    if (pw_stream_connect(c->stream, PW_DIRECTION_INPUT, PW_ID_ANY,
            PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_DONT_RECONNECT,
            &param, 1) < 0) c->failed = true;
}

static void error(void *data, uint32_t id, int seq, int res, const char *msg) {
    if (id == PW_ID_CORE) ((struct capture *)data)->failed = true;
}

static const struct pw_registry_events registry_events = {
    PW_VERSION_REGISTRY_EVENTS, .global = global, .global_remove = removed
};
static const struct pw_core_events core_events = {
    PW_VERSION_CORE_EVENTS, .done = done, .error = error
};

void capture_close(struct capture *c) {
    if (c->stream) pw_stream_destroy(c->stream);
    if (c->registry) pw_proxy_destroy((struct pw_proxy *)c->registry);
    if (c->core) pw_core_disconnect(c->core);
    if (c->context) pw_context_destroy(c->context);
    if (c->loop) { pw_loop_leave(c->loop); pw_loop_destroy(c->loop); }
    free(c);
}

static void ensure_pipewire(void) {
    static bool initialized;
    if (!initialized) { pw_init(NULL, NULL); initialized = true; }
}

struct capture *capture_open(const char *player, void *detector, int *fd) {
    ensure_pipewire();
    struct capture *c = calloc(1, sizeof(*c));
    if (!c) return NULL;
    c->detector = detector;
    snprintf(c->player, sizeof(c->player), "%s", player);
    c->target = PW_ID_ANY;
    if (!(c->loop = pw_loop_new(NULL))) goto fail;
    pw_loop_enter(c->loop);
    // This client only consumes buffers on its main loop. No RT privileges,
    // session management or device factories are needed.
    struct pw_properties *opts = pw_properties_new(
        "module.rt", "false", "module.client-device", "false",
        "module.metadata", "false", "module.session-manager", "false", NULL);
    if (!(c->context = pw_context_new(c->loop, opts, 0))) goto fail;
    if (!(c->core = pw_context_connect(c->context, NULL, 0))) goto fail;
    pw_core_add_listener(c->core, &c->core_events, &core_events, c);
    if (!(c->registry = pw_core_get_registry(c->core, PW_VERSION_REGISTRY, 0))) goto fail;
    pw_registry_add_listener(c->registry, &c->globals, &registry_events, c);
    c->seq = pw_core_sync(c->core, PW_ID_CORE, 0);
    *fd = pw_loop_get_fd(c->loop);
    if (*fd >= 0 && c->seq >= 0) return c;
fail:
    capture_close(c);
    return NULL;
}

bool capture_dispatch(struct capture *c) {
    return pw_loop_iterate(c->loop, 0) >= 0 && !c->failed;
}

// One mono cue. The caller owns the samples until cue_close.
struct cue {
    struct pw_loop *loop;
    struct pw_stream *stream;
    const float *samples;
    size_t left;
    bool done, draining;
};

static void cue_fill(void *data) {
    struct cue *c = data;
    if (c->draining) return;
    struct pw_buffer *b = pw_stream_dequeue_buffer(c->stream);
    if (!b) return;
    struct spa_data *d = &b->buffer->datas[0];
    size_t n = SPA_MIN(c->left, d->maxsize / sizeof(float));
    if (b->requested && n > b->requested) n = b->requested;
    if (!n || !d->data || !d->chunk) { c->done = true; return; }
    memcpy(d->data, c->samples, n * sizeof(float));
    d->chunk->offset = 0;
    d->chunk->stride = sizeof(float);
    d->chunk->size = n * sizeof(float);
    b->size = n;
    c->samples += n;
    c->left -= n;
    if (pw_stream_queue_buffer(c->stream, b) < 0) c->done = true;
    if (!c->left) {
        c->draining = true;
        if (pw_stream_flush(c->stream, true) < 0) c->done = true;
    }
}

static void cue_end(void *data) { ((struct cue *)data)->done = true; }
static void cue_state(void *data, enum pw_stream_state old,
                      enum pw_stream_state state, const char *reason) {
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED)
        cue_end(data);
}
static const struct pw_stream_events cue_events = {
    PW_VERSION_STREAM_EVENTS, .process = cue_fill, .drained = cue_end,
    .state_changed = cue_state
};

void cue_close(struct cue *c) {
    if (c->stream) pw_stream_destroy(c->stream);
    if (c->loop) { pw_loop_leave(c->loop); pw_loop_destroy(c->loop); }
    free(c);
}

struct cue *cue_open(const float *samples, size_t count, int *fd) {
    ensure_pipewire();
    struct cue *c = calloc(1, sizeof(*c));
    if (!c) return NULL;
    c->samples = samples;
    c->left = count;
    if (!(c->loop = pw_loop_new(NULL))) goto fail;
    pw_loop_enter(c->loop);
    c->stream = pw_stream_new_simple(c->loop, "Thanatos Familiar",
        pw_properties_new(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CATEGORY,
                          "Playback", PW_KEY_MEDIA_ROLE, "Notification", NULL),
        &cue_events, c);
    if (!c->stream) goto fail;
    uint8_t buf[512];
    struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(buf, sizeof(buf));
    struct spa_audio_info_raw info = { .format = SPA_AUDIO_FORMAT_F32,
        .rate = 48000, .channels = 1, .position = { SPA_AUDIO_CHANNEL_MONO } };
    const struct spa_pod *param = spa_format_audio_raw_build(&builder, SPA_PARAM_EnumFormat, &info);
    if (pw_stream_connect(c->stream, PW_DIRECTION_OUTPUT, PW_ID_ANY,
        PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_DONT_RECONNECT,
        &param, 1) < 0) goto fail;
    *fd = pw_loop_get_fd(c->loop);
    if (*fd >= 0) return c;
fail:
    cue_close(c);
    return NULL;
}

bool cue_dispatch(struct cue *c) {
    return pw_loop_iterate(c->loop, 0) >= 0 && !c->done;
}
