# kaniran build targets.
#
# kaniran-server-build-and-push
#   Builds the kaniran-server image with the FST archive at $KANIRAN_FST_RKYV
#   copied in as /data/kaniran.rkyv, stamps the commit + UTC build time
#   (reported by GET /health), and pushes it to ghcr.io as :<commit> and
#   :latest. Needs `docker login ghcr.io` first.
#
#     KANIRAN_FST_RKYV=/abs/path/to/kaniran_jmdict_2026_12_09_fst.rkyv \
#       make kaniran-server-build-and-push
#
# Overridable:
#   KANIRAN_IMAGE     image name   (default ghcr.io/davidrideout/kaniran-server)
#   KANIRAN_PLATFORM  target platform (default linux/amd64)

KANIRAN_IMAGE ?= ghcr.io/davidrideout/kaniran-server
KANIRAN_PLATFORM ?= linux/amd64

# Holds only the archive; handed to docker as the `archive` build context.
ARCHIVE_STAGE := target/kaniran-server-image

# 8-char commit hash, `-dirty` when the tree differs from it.
GIT_COMMIT := $(shell git rev-parse --short=8 HEAD)$(shell git status --porcelain | grep -q . && echo -dirty)
BUILD_TIMESTAMP := $(shell date -u +%Y-%m-%dT%H:%M:%SZ)

.PHONY: kaniran-server-build-and-push
kaniran-server-build-and-push:
	@test -n "$(KANIRAN_FST_RKYV)" || { echo "KANIRAN_FST_RKYV is not set: path to the FST .rkyv archive to copy into the image" >&2; exit 1; }
	@test -f "$(KANIRAN_FST_RKYV)" || { echo "KANIRAN_FST_RKYV=$(KANIRAN_FST_RKYV): no such file" >&2; exit 1; }
	@echo "image: $(KANIRAN_IMAGE):$(GIT_COMMIT) (+ :latest), $(KANIRAN_PLATFORM), built $(BUILD_TIMESTAMP)"
	@echo "archive: $(KANIRAN_FST_RKYV)"
	rm -rf $(ARCHIVE_STAGE)
	mkdir -p $(ARCHIVE_STAGE)
	ln "$(KANIRAN_FST_RKYV)" $(ARCHIVE_STAGE)/kaniran.rkyv 2>/dev/null \
		|| cp -p "$(KANIRAN_FST_RKYV)" $(ARCHIVE_STAGE)/kaniran.rkyv
	docker buildx build \
		--platform $(KANIRAN_PLATFORM) \
		--build-context archive=$(ARCHIVE_STAGE) \
		--build-arg KANIRAN_GIT_COMMIT=$(GIT_COMMIT) \
		--build-arg KANIRAN_BUILD_TIMESTAMP=$(BUILD_TIMESTAMP) \
		--tag $(KANIRAN_IMAGE):$(GIT_COMMIT) \
		--tag $(KANIRAN_IMAGE):latest \
		--push \
		.
