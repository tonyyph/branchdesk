// Tiny iOS Simulator process for tests and the gate: logs v1-shaped JSON
// events through os_log (unified logging), like an app would.
// Build: xcrun --sdk iphonesimulator clang -target arm64-apple-ios17.0-simulator emitter.c -o bd-emitter
// Run:   xcrun simctl spawn <udid> /abs/path/bd-emitter <run-tag> <count> [interval-ms]
#include <os/log.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(int argc, char **argv) {
    const char *tag = argc > 1 ? argv[1] : "ios";
    int count = argc > 2 ? atoi(argv[2]) : 10;
    int interval = argc > 3 ? atoi(argv[3]) : 50;
    os_log_t log = os_log_create("dev.branchdesk.emitter", "events");
    for (int i = 0; i < count; i++) {
        const char *step = (i % 4 == 3) ? "cache.merge" : "http.request";
        os_log(log,
               "{\"schema_version\":1,\"operation\":\"refresh_transactions\",\"step\":\"%{public}s\","
               "\"correlation\":{\"request_id\":\"req_%{public}s_%d\"},"
               "\"payload\":{\"n\":%d,\"token\":\"not-a-real-secret\"}}",
               step, tag, i, i);
        usleep(interval * 1000);
    }
    os_log_error(log, "emitter done: %{public}s", tag);
    return 0;
}
