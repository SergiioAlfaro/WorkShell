# OpenSSH test server for integration tests (TESTING_STRATEGY §3.2 b).
# Local/CI use only: weak test credentials, never expose outside the test network.
ARG BASE=debian:13
FROM ${BASE}

ARG SFTP=on
ARG SCP=on
ARG BUSYBOX=off
ARG KNOCK=off
ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update \
 && apt-get install -y --no-install-recommends openssh-server openssh-client procps coreutils \
    vim nano htop less tmux mc ncurses-term locales \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /run/sshd \
 && ssh-keygen -A

# alice: password only. bob: public key only (key mounted at runtime).
RUN useradd -m -s /bin/bash alice && echo 'alice:alice-test-password' | chpasswd \
 && useradd -m -s /bin/bash bob && passwd -l bob \
 && mkdir -p /home/bob/.ssh && chmod 700 /home/bob/.ssh && chown bob:bob /home/bob/.ssh

# BusyBox variant (monitor tests, RNF-44): BusyBox applets shadow coreutils
# and procps through /usr/local/bin (first in sshd's default PATH), and the
# users' shell is BusyBox ash, like on Alpine.
# BUSYBOX=installed only installs it (the monitor lab uses its applets to
# test fallbacks that do not depend on the hidden /proc file).
RUN if [ "$BUSYBOX" != off ]; then \
      apt-get update && apt-get install -y --no-install-recommends busybox-static \
      && rm -rf /var/lib/apt/lists/*; fi \
 && if [ "$BUSYBOX" = on ]; then \
      for a in sh ash cat df free uname uptime ps top head tail grep sed awk ls hostname; do \
           ln -sf /bin/busybox "/usr/local/bin/$a"; done \
      && echo /usr/local/bin/sh >> /etc/shells \
      && usermod -s /usr/local/bin/sh alice && usermod -s /usr/local/bin/sh bob; \
    fi

# Port-knocking variant (Phase 9): knockd opens port 22 in the container's
# own firewall for the source address that sent the sequence. Only ever
# reached from this machine through the test bridge network.
RUN if [ "$KNOCK" = on ]; then \
      apt-get update && apt-get install -y --no-install-recommends knockd iptables \
      && rm -rf /var/lib/apt/lists/*; fi
COPY knockd.conf /etc/sshm-knockd.conf

COPY sshd_config /etc/ssh/sshd_config
RUN if [ "$SFTP" = off ]; then sed -i '/^Subsystem/d' /etc/ssh/sshd_config; fi \
 && if [ "$SCP" = off ]; then rm -f /usr/bin/scp; fi

COPY entrypoint.sh /entrypoint.sh
EXPOSE 22
ENTRYPOINT ["/bin/sh", "/entrypoint.sh"]
