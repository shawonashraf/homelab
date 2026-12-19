# Temporary overlay on LiteLLM v1.116.0-dev.1 carrying upstream PR #59593
# (decisions-mode models as safeguards_classifier_model, merged 2026-12-19) and
# the Gemini prompt_feedback guard from PR #59020 until a tagged release ships
# both. Drop this Dockerfile and point compose.yaml back at an upstream image
# once a release >= v1.116.0-dev.2 / v1.116.0 is published.
FROM ghcr.io/berriai/litellm:v1.116.0-dev.1

COPY --chown=nonroot:root apply-patches.py /tmp/litellm-patch/apply-patches.py
COPY --chown=nonroot:root patches /tmp/litellm-patch/patches

RUN python /tmp/litellm-patch/apply-patches.py /tmp/litellm-patch/patches \
    && rm -rf /tmp/litellm-patch
