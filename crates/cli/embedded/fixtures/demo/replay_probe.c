
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int enabled(const char *name) {
    const char *value = getenv(name);
    return value != NULL && strcmp(value, "1") == 0;
}

int main(void) {
    if (enabled("CW_CACHE_ENABLED") || enabled("CW_FALLBACK_ENABLED")) {
        puts("cache-ready");
        return 0;
    }
    puts("cache-or-fallback-unavailable");
    return 42;
}
