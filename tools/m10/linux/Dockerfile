FROM rust:1.95.0-bookworm@sha256:6258907abe69656e41cd992e0b705cdcfabcbbe3db374f92ed2d47121282d4a1
COPY z3.deb /tmp/z3.deb
RUN echo 'ea6f8b31e4ab7912b9293f7a8acbbc3b74f3c36162fa3ce578d6bf17d2164e53  /tmp/z3.deb' | sha256sum -c - && dpkg -i /tmp/z3.deb && python3 --version && z3 --version
