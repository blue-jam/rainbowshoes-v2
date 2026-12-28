# Firebase Authentication emulator, for development and E2E only.
FROM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e
RUN npm install --global firebase-tools@16.0.1
WORKDIR /emulator
COPY --chown=node:node firebase.json ./
# The CLI writes its log to the working directory.
RUN chown node:node /emulator
USER node
EXPOSE 9099
# A demo- project never reaches real Firebase.
CMD ["firebase", "emulators:start", "--only", "auth", "--project", "demo-rainbowshoes"]
