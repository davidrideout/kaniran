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
# release
#   Releases the version in Cargo.toml from master: pushes the image, tagged
#   :<version> as well, pushes master and the git tag <version>, then creates
#   the GitHub release with the gzipped archive attached under its own file
#   name. Stops before pushing anything when a tracked file has changes, a
#   crate holds an untracked file, or the git tag is on another commit. After
#   a failure, run it again. Needs `docker login ghcr.io` and `gh auth login`
#   first.
#
#     KANIRAN_FST_RKYV=/abs/path/to/ichiran_jmdict_2026_06_03_fst.rkyv \
#       make release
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

IMAGE_TAGS := $(GIT_COMMIT) latest

# [workspace.package] version: the release's git tag, image tag and title.
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
RELEASE_STAGE := target/kaniran-release
RELEASE_ASSET := $(RELEASE_STAGE)/$(notdir $(KANIRAN_FST_RKYV)).gz

.PHONY: check-archive
check-archive:
	@test -n "$(KANIRAN_FST_RKYV)" || { echo "KANIRAN_FST_RKYV is not set: path to the FST .rkyv archive" >&2; exit 1; }
	@test -f "$(KANIRAN_FST_RKYV)" || { echo "KANIRAN_FST_RKYV=$(KANIRAN_FST_RKYV): no such file" >&2; exit 1; }

.PHONY: kaniran-server-build-and-push
kaniran-server-build-and-push: check-archive
	@echo "image: $(KANIRAN_IMAGE), tags $(IMAGE_TAGS), $(KANIRAN_PLATFORM), built $(BUILD_TIMESTAMP)"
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
		$(foreach tag,$(IMAGE_TAGS),--tag $(KANIRAN_IMAGE):$(tag)) \
		--push \
		.

.PHONY: check-release
check-release: check-archive
	@branch=$$(git rev-parse --abbrev-ref HEAD); \
		test "$$branch" = master || { echo "on branch $$branch: releases are made from master" >&2; exit 1; }
	@changes=$$(git status --porcelain --untracked-files=no; git ls-files --others --exclude-standard -- 'kaniran-*'); \
		test -z "$$changes" || { printf 'uncommitted changes:\n%s\n' "$$changes" >&2; exit 1; }
	@git fetch --quiet --tags origin
	@tagged=$$(git rev-parse --quiet --verify 'refs/tags/$(VERSION)^{commit}'); \
		test -z "$$tagged" || test "$$tagged" = "$$(git rev-parse HEAD)" \
		|| { echo "tag $(VERSION) is on another commit: raise the version in Cargo.toml" >&2; exit 1; }

.PHONY: release
release: check-release
	@echo "release: $(VERSION), archive $(notdir $(RELEASE_ASSET))"
	rm -rf $(RELEASE_STAGE)
	mkdir -p $(RELEASE_STAGE)
	gzip -9 -n -c "$(KANIRAN_FST_RKYV)" > "$(RELEASE_ASSET)"
	commit=$$(git rev-parse --short=8 HEAD) && $(MAKE) kaniran-server-build-and-push \
		GIT_COMMIT=$$commit IMAGE_TAGS="$$commit $(VERSION) latest"
	git rev-parse --quiet --verify refs/tags/$(VERSION) >/dev/null || git tag -a $(VERSION) -m $(VERSION)
	git push --atomic origin master $(VERSION)
	gh release create $(VERSION) "$(RELEASE_ASSET)" --verify-tag --title $(VERSION) --notes ""
