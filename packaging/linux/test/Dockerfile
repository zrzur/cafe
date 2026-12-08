# A small Linux server with systemd, to test the packages as on a real one:
#   docker build --build-arg BASE=ubuntu:24.04 -t zrzur-cafe-systemd .
ARG BASE=ubuntu:24.04
FROM ${BASE}
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends systemd systemd-sysv dbus iproute2 curl ca-certificates python3 procps \
    && apt-get clean && rm -rf /var/lib/apt/lists/* \
    && systemctl mask systemd-logind getty.target console-getty.service
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
