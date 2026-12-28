# OpenSearch with analysis-icu, analysis-sudachi and SudachiDict.
# The plugin reads dictionaries in the V0 format (Java Sudachi 0.8.0), so the worker must use the same format.
# The dictionary host serves no HTTPS. The checksum below guards the download.
FROM debian:trixie-slim AS dictionary
RUN apt-get update && apt-get install -y --no-install-recommends unzip
ADD --checksum=sha256:7001000b26608be75e6d58501b0afacf2020de5176e567e9b16a75d7aab21199 \
    http://sudachi.s3-website-ap-northeast-1.amazonaws.com/sudachidict/sudachi-dictionary-20261015-core.zip \
    /tmp/dictionary.zip
RUN unzip -q /tmp/dictionary.zip -d /tmp/unpacked && mv /tmp/unpacked/sudachi-dictionary-20261015 /dictionary

FROM opensearchproject/opensearch:3.5.0@sha256:dbb01641baadae5104e18acd888bf05e8fdd9af3567fd30624a76ba3e5a31dec
ADD --checksum=sha256:5ad76f62145c3725614233b97f613c5d2930523ab3f75696cfc37176feea559d --chown=opensearch:opensearch \
    https://github.com/WorksApplications/elasticsearch-sudachi/releases/download/v3.6.0/opensearch-3.5.0-analysis-sudachi-3.6.0.zip \
    /tmp/analysis-sudachi.zip
RUN bin/opensearch-plugin install --batch analysis-icu \
 && bin/opensearch-plugin install --batch file:///tmp/analysis-sudachi.zip
# system_core.dic, LEGAL and the license travel together.
COPY --from=dictionary --chown=opensearch:opensearch /dictionary/ /usr/share/opensearch/config/sudachi/
RUN mkdir -p /usr/share/opensearch/config/sudachi/user
