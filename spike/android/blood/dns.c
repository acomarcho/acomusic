#include <arpa/inet.h>
#include <netdb.h>
#include <stddef.h>
#include <string.h>
#include <sys/socket.h>

/* Writes the host's IPv4 addresses to out, separated by spaces. Returns the length, or -1. */
long long spike_lookup(const char *host, char *out, size_t cap) {
    struct addrinfo hints = {.ai_family = AF_INET, .ai_socktype = SOCK_STREAM}, *list;
    size_t n = 0;
    if (getaddrinfo(host, NULL, &hints, &list) != 0) return -1;
    for (struct addrinfo *a = list; a && n + INET_ADDRSTRLEN + 1 < cap; a = a->ai_next) {
        if (n) out[n++] = ' ';
        inet_ntop(AF_INET, &((struct sockaddr_in *)a->ai_addr)->sin_addr, out + n, INET_ADDRSTRLEN);
        n += strlen(out + n);
    }
    freeaddrinfo(list);
    return (long long)n;
}
