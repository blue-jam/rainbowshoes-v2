FROM postgres:18@sha256:6ffe8a1f493d046f17c6ba72238347d9b9c63bf90d1dd385ecee394942eaf8bc
RUN apt-get update \
 && apt-get install -y --no-install-recommends bash ca-certificates rclone tzdata \
 && rm -rf /var/lib/apt/lists/*
COPY deploy/backup.sh /usr/local/bin/rainbowshoes-backup
RUN chmod 0755 /usr/local/bin/rainbowshoes-backup
ENV TZ=Asia/Tokyo
ENTRYPOINT ["/usr/local/bin/rainbowshoes-backup"]
