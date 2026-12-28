# Build context: the repository root.
FROM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS build
ENV NEXT_TELEMETRY_DISABLED=1 CI=true
RUN npm install --global pnpm@12.31.0
WORKDIR /src
COPY apps/web/package.json apps/web/pnpm-lock.yaml apps/web/pnpm-workspace.yaml ./
COPY apps/web/codegen/package.json codegen/
RUN pnpm install --frozen-lockfile
COPY apps/web/ ./
RUN pnpm build

FROM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e
ENV NODE_ENV=production NEXT_TELEMETRY_DISABLED=1 HOSTNAME=0.0.0.0 PORT=3000
WORKDIR /app
COPY --from=build /src/.next/standalone ./
COPY --from=build /src/.next/static ./.next/static
COPY LICENSE /usr/share/doc/rainbowshoes/
USER node
EXPOSE 3000
CMD ["node", "server.js"]
