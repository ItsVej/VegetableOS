#!/usr/bin/env bash
set -euo pipefail

[[ "$IMAGE" =~ ^ghcr\.io/itsvej/vegetableos:[a-zA-Z0-9_][a-zA-Z0-9_.-]{0,127}$ ]] || {
  echo "Invalid IMAGE tag: $IMAGE" >&2
  exit 1
}
[[ "$COMMIT_SHA" =~ ^[a-f0-9]{40}$ ]] || {
  echo "Invalid COMMIT_SHA: $COMMIT_SHA" >&2
  exit 1
}

unrechunked="veg-build:$COMMIT_SHA"
docker build -f image/Containerfile --build-context workspace-template=target/template \
  --label org.opencontainers.image.source=https://github.com/ItsVej/VegetableOS \
  --label "org.opencontainers.image.revision=$COMMIT_SHA" -t "$unrechunked" .
rm -rf target/template
docker builder prune -af
df -h .

bash image/rechunk.sh "$unrechunked" "$IMAGE"
bash image/verify-rechunk.sh "$unrechunked" "$IMAGE"
test "$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$IMAGE")" = "$COMMIT_SHA"
docker run --rm "$IMAGE" bootc container lint --fatal-warnings

push_log=$(mktemp)
cleanup() {
  rm -f "$push_log"
  docker logout ghcr.io >/dev/null 2>&1 || true
}
trap cleanup EXIT

printf '%s' "$GHCR_TOKEN" | docker login ghcr.io -u "$GHCR_USER" --password-stdin
unset GHCR_TOKEN
docker push "$IMAGE" | tee "$push_log"

digest=$(sed -nE 's/.*digest: (sha256:[a-f0-9]{64}) size: [0-9]+$/\1/p' "$push_log" | tail -n 1)
[[ "$digest" =~ ^sha256:[a-f0-9]{64}$ ]] || {
  echo 'Failed to parse pushed digest from docker push output' >&2
  exit 1
}
ref="ghcr.io/itsvej/vegetableos@$digest"
echo "Published $ref"
if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  echo "image_ref=$ref" >> "$GITHUB_OUTPUT"
fi
