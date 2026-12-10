# `tools config` reads .env and renders it per consumer. Recipes capture an
# export block before eval, so a tool failure fails the recipe.

ios_dir   := "src/eigin_ios"

relay_dir := "src/eigin_relay"
infra_dir := "infra/scaleway"
log_dir   := "logs"
tools     := "cargo run --quiet --manifest-path tools/Cargo.toml --"

# --- Cross-cutting ---

[doc('Generate shared SDK runtime notices (pass --check to verify)')]
sdk-notices *args="":
    {{ tools }} sdk-notices {{ args }}

[doc('Manage product and SDK versions (show | sync | check)')]
version action="show":
    {{ tools }} version {{ quote(action) }}

[doc('Regenerate outputs (all | ios | web | docs | sdk [apple|web|all]; default all)')]
generate target="all" sdk_target="":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ {{ quote(target) }} != "web" ] && [ {{ quote(target) }} != "docs" ] && [ {{ quote(target) }} != "sdk" ]; then
        vars="$({{ tools }} config export ios)"
        eval "$vars"
    fi
    args=({{ quote(target) }})
    if [ -n {{ quote(sdk_target) }} ]; then args+=({{ quote(sdk_target) }}); fi
    {{ tools }} generate "${args[@]}"

[doc('Config (init | check | secret <NAME> <env> | export contributors|ios|relay|tf-vars [env])')]
config *args="check":
    {{ tools }} config {{ args }}

[doc('Auto-format all code')]
format:
    {{ tools }} format

[doc('Lint all code')]
lint:
    {{ tools }} lint

[doc('Run screening evaluation, score saved predictions, or check the corpus')]
eval target input="":
    #!/usr/bin/env bash
    set -euo pipefail
    target={{ quote(target) }}
    input={{ quote(input) }}
    case "$target" in
        screening)
            if [[ "$input" == "--check-corpus" ]]; then
                python3 -B tools/evals/screening/run.py --check-corpus
            elif [[ "$input" == "--tool-result" ]]; then
                cargo run --quiet --offline --locked --manifest-path tools/Cargo.toml --example screening-predict -- --tool-result
            elif [[ -n "$input" ]]; then
                python3 -B tools/evals/screening/run.py -- "$input"
            else
                cargo run --quiet --offline --locked --manifest-path tools/Cargo.toml --example screening-predict \
                    | python3 -B tools/evals/screening/run.py -- -
            fi
            ;;
        *) echo "Unknown evaluation target: $target" >&2; exit 1 ;;
    esac

[doc('Scan dependencies and the Relay image for vulnerabilities (all | deps | image)')]
security scope="all":
    {{ tools }} security {{ scope }}

[doc('Install git hooks (one-time setup)')]
hooks:
    {{ tools }} hooks install

[doc('Build or serve the docs (build | serve)')]
docs command="build":
    #!/usr/bin/env bash
    set -euo pipefail
    {{ tools }} generate docs
    case "{{ command }}" in
        build) cd docs && mdbook build ;;
        serve) cd docs && mdbook serve ;;
        *) echo "Unknown docs command: {{ command }}"; exit 1 ;;
    esac

# --- Test ---

[private]
_test-ios env="staging" verbose="false" selector="": (generate "ios")
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z ${IOS_TEST_DESTINATION:-} ]]; then
        args=(--env {{ quote(env) }} --selector {{ quote(selector) }})
        if [ {{ quote(verbose) }} = "true" ]; then args+=(--verbose); fi
        {{ tools }} test ios "${args[@]}"
        exit $?
    fi
    scheme=$([ "{{ env }}" = "staging" ] && echo "EiginDev" || echo "Eigin")
    args=(-project "{{ ios_dir }}/Eigin-iOS.xcodeproj"
        -scheme "$scheme" -destination "$IOS_TEST_DESTINATION"
        -derivedDataPath "${IOS_TEST_DERIVED_DATA:-{{ ios_dir }}/DerivedData}" -skipMacroValidation
        -skip-testing:EiginTests/ProviderIntegrationTests)
    if [[ -n ${IOS_TEST_RESULT_BUNDLE:-} ]]; then args+=(-resultBundlePath "$IOS_TEST_RESULT_BUNDLE"); fi
    if [[ -n ${IOS_TEST_PACKAGES:-} ]]; then args+=(-clonedSourcePackagesDirPath "$IOS_TEST_PACKAGES"); fi
    if [[ ${IOS_TEST_AD_HOC_SIGNING:-false} == true ]]; then
        args+=(CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM=)
    fi
    if [ "{{ verbose }}" = "true" ]; then
        xcodebuild "${args[@]}" test
    else
        {{ tools }} exec --log "{{ log_dir }}/ios-test.log" --label "Running iOS tests" -- \
            xcodebuild "${args[@]}" test
    fi

[private]
_test-relay verbose="false":
    if [ "{{ verbose }}" = "true" ]; then \
        cd {{ relay_dir }} && cargo test; \
    else \
        {{ tools }} exec --log "{{ log_dir }}/relay-test.log" --label "Running relay tests" -- \
            sh -c 'cd {{ relay_dir }} && cargo test'; \
    fi

[arg("verbose", short="v", long="verbose", value="true")]
[doc('Run tests (target: all | ios | relay | web | website | contributor | sdk | cli, variant: unit | postgres | iOS test selector)')]
test target="all" variant="unit" env="staging" verbose="false":
    #!/usr/bin/env bash
    set -e
    if [ {{ quote(target) }} = "ios" ] || [ {{ quote(target) }} = "all" ]; then
        selector=""
        if [ {{ quote(target) }} = "ios" ] && [ {{ quote(variant) }} != "unit" ]; then selector={{ quote(variant) }}; fi
        just _test-ios {{ quote(env) }} {{ quote(verbose) }} "$selector"
    fi
    if [ "{{ target }}" = "relay" ] || [ "{{ target }}" = "all" ]; then
        if [ "{{ variant }}" = "postgres" ]; then
            just _test-relay-postgres
        else
            just _test-relay {{ verbose }}
        fi
    fi
    if [ "{{ target }}" = "sdk" ]; then just _test-sdk; fi
    if [ "{{ target }}" = "all" ]; then
        just _test-sdk-rust
        just _test-sdk-apple
    fi
    if [ "{{ target }}" = "cli" ] || [ "{{ target }}" = "all" ]; then just _test-cli; fi
    if [ "{{ target }}" = "website" ]; then just _test-website; fi
    if [ "{{ target }}" = "contributor" ]; then
        if [ "{{ variant }}" = "postgres" ]; then
            just _test-contributor-postgres
        else
            npm run test --workspace @eigin/contributors
            npm run test:content --workspace @eigin/contributors
        fi
    fi
    if [ "{{ target }}" = "web" ] || [ "{{ target }}" = "all" ]; then just _test-web; fi

# Compile both web consumers against freshly generated design assets.
[private]
_test-web:
    {{ tools }} generate web
    npm run test --workspaces --if-present

[private]
_test-website:
    {{ tools }} generate web
    npm run test --workspace @eigin/website
    npm run test:e2e --workspace @eigin/website

[private]
_build-web:
    {{ tools }} generate web
    npm run build --workspaces --if-present

[private]
_test-relay-postgres:
    #!/usr/bin/env bash
    set -e
    container=$(docker run --rm -d -p 5432:5432 -e POSTGRES_PASSWORD=postgres postgres:16)
    trap "docker stop $container" EXIT
    echo "Waiting for Postgres to be ready..."
    until docker exec "$container" pg_isready -U postgres -q; do sleep 0.5; done
    DATABASE_URL=postgres://postgres:postgres@localhost/postgres \
        cargo test --manifest-path {{ relay_dir }}/Cargo.toml -- --ignored --nocapture

[private]
_test-contributor-postgres:
    {{ tools }} generate web
    bash src/eigin_contributors/scripts/test-postgres.sh

# --- Build ---

[private]
_build-ios env="staging" verbose="false": (generate "ios")
    #!/usr/bin/env bash
    scheme=$([ "{{ env }}" = "staging" ] && echo "EiginDev" || echo "Eigin")
    if [ "{{ verbose }}" = "true" ]; then
        xcodebuild -project "{{ ios_dir }}/Eigin-iOS.xcodeproj" \
            -scheme "$scheme" -destination 'generic/platform=iOS Simulator' -derivedDataPath "{{ ios_dir }}/DerivedData" -skipMacroValidation build
    else
        {{ tools }} exec --log "{{ log_dir }}/ios-build.log" --label "Building Eigin for iOS" -- \
            xcodebuild -project "{{ ios_dir }}/Eigin-iOS.xcodeproj" \
                -scheme "$scheme" -destination 'generic/platform=iOS Simulator' -derivedDataPath "{{ ios_dir }}/DerivedData" -skipMacroValidation build
    fi

[private]
_build-relay verbose="false":
    if [ "{{ verbose }}" = "true" ]; then \
        cd {{ relay_dir }} && cargo build --release; \
    else \
        {{ tools }} exec --log "{{ log_dir }}/relay-build.log" --label "Building Eigin relay" -- \
            sh -c 'cd {{ relay_dir }} && cargo build --release'; \
    fi

[arg("verbose", short="v", long="verbose", value="true")]
[doc('Build all targets (target: all | ios | relay | web | sdk | cli)')]
build target="all" env="staging" verbose="false":
    @if [ "{{ target }}" = "ios"   ] || [ "{{ target }}" = "all" ]; then just _build-ios {{ env }} {{ verbose }}; fi
    @if [ "{{ target }}" = "relay" ] || [ "{{ target }}" = "all" ]; then just _build-relay {{ verbose }}; fi
    @if [ "{{ target }}" = "web" ] || [ "{{ target }}" = "all" ]; then just _build-web; fi
    @if [ "{{ target }}" = "sdk" ] || [ "{{ target }}" = "all" ]; then just _build-sdk; fi
    @if [ "{{ target }}" = "cli" ] || [ "{{ target }}" = "all" ]; then just _build-cli; fi

[private]
_build-sdk:
    {{ tools }} build-sdk

[private]
_build-cli:
    cargo +1.99.1 build --locked --manifest-path src/eigin_cli/Cargo.toml

[private]
_test-sdk: _test-sdk-rust _test-sdk-apple _test-sdk-web

[private]
_test-sdk-rust: _build-sdk
    {{ tools }} sdk-prompts --check
    cargo test --locked --manifest-path tools/Cargo.toml --bin eigin-tools prompts::
    cargo +1.99.1 test --locked --manifest-path src/eigin_sdk/Cargo.toml --features binding-tests
    cargo +1.99.1 clippy --locked --manifest-path src/eigin_sdk/Cargo.toml --all-targets -- -D warnings
    cargo +1.99.1 clippy --locked --manifest-path src/eigin_sdk/Cargo.toml --all-targets --features binding-tests -- -D warnings
    cargo +1.99.1 fmt --manifest-path src/eigin_sdk/Cargo.toml --all -- --check

[private]
_test-cli:
    cargo +1.99.1 test --locked --manifest-path src/eigin_cli/Cargo.toml

[private]
_test-sdk-apple:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$(uname -s)" != "Darwin" ]; then
        echo "Skipping Apple SDK checks: macOS and Xcode required."
        exit 0
    fi
    {{ tools }} generate sdk apple
    {{ tools }} check-sdk-bindings apple
    swift test --package-path src/eigin_sdk/apple/EiginSDK

[private]
_test-sdk-web:
    {{ tools }} generate sdk web
    npm test --workspace @eigin/sdk

[doc('Roll back the contributor portal to a known healthy image digest')]
rollback-contributor digest:
    #!/usr/bin/env bash
    set -euo pipefail
    vars="$({{ tools }} config export tf-vars production)"
    eval "$vars"
    {{ tools }} contributor rollback {{ quote(digest) }}

# --- Release ---

# No arguments releases iOS staging beta; website explicitly selects production publishing.
[doc('Publish a release (ios [staging|production] [track] | website [production]); iOS defaults to staging beta')]
release target="ios" env="" track="":
    #!/usr/bin/env bash
    set -euo pipefail
    target={{ quote(target) }}
    environment={{ quote(env) }}
    release_track={{ quote(track) }}
    if [ "$target" = "website" ]; then
        if [ -n "$environment" ] && [ "$environment" != "production" ]; then echo "Website releases support production only"; exit 1; fi
        if [ -n "$release_track" ]; then echo "Website releases do not accept an iOS track"; exit 1; fi
        vars="$({{ tools }} config export tf-vars production)"
        eval "$vars"
        {{ tools }} website release
        exit 0
    fi
    if [ "$target" != "ios" ]; then echo "Unknown release target: $target"; exit 1; fi
    environment="${environment:-staging}"
    release_track="${release_track:-beta}"
    case "$environment" in staging|production) ;; *) echo "Unknown release environment: $environment"; exit 1 ;; esac
    just generate
    {{ tools }} version check
    case "$release_track" in
        beta)        lane=beta ;;
        metadata)    lane=sync_metadata ;;
        iap)         lane=sync_iap ;;
        screenshots) lane=screenshots ;;
        sync-screenshots) lane=sync_screenshots ;;
        *) echo "Unknown release track: $release_track"; exit 1 ;;
    esac
    # fastlane reads BUNDLE_ID / DEVELOPMENT_TEAM / ASC_* from the environment.
    vars="$({{ tools }} config export ios)"
    eval "$vars"
    # Exported empty for simulator builds, so a release must assert a real one.
    if [ -z "${DEVELOPMENT_TEAM:-}" ]; then
        echo "DEVELOPMENT_TEAM is not set in .env — required to sign a release."; exit 1
    fi
    {{ tools }} exec --log "{{ log_dir }}/ios-release.log" --label "Releasing Eigin for iOS ($environment/$release_track)" -- \
        sh -c 'cd {{ ios_dir }} && bundle exec fastlane ios "$1" "env:$2"' sh "$lane" "$environment"

# --- Grants ---

# Generate or sign credit grant tokens.
#
# Local dev key in {{ relay_dir }}/config/grant (gitignored, local testing only):
#   just grant keygen
#   just grant sign
#   just grant sign eigin.credits.v1.grant.500
#
# Remote: sign with a deployed environment's Terraform-generated key
# (pulled from state into the environment, never written to disk):
#   just grant sign-remote staging
#   just grant sign-remote staging eigin.credits.v1.grant.500
[doc('Generate or sign credit grant tokens (keygen | sign | sign-remote)')]
grant command="keygen" *args:
    #!/usr/bin/env bash
    set -euo pipefail
    grant_dir="{{ relay_dir }}/config/grant"
    default_product="eigin.credits.v1.grant.500"
    args=({{ args }})
    case "{{ command }}" in
        keygen) {{ tools }} grant keygen --out-dir "$grant_dir" ;;
        sign)
            product="${args[0]:-$default_product}"
            if [ ! -f "$grant_dir/grant_private.pem" ]; then
                echo "No local signing key. Run 'just grant keygen' first."; exit 1
            fi
            {{ tools }} grant sign --private-key "$grant_dir/grant_private.pem" --product "$product"
            ;;
        sign-remote)
            env="${args[0]:-staging}"
            product="${args[1]:-$default_product}"
            vars="$({{ tools }} config export tf-vars "$env")"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select -or-create "$env" >/dev/null
            GRANT_PRIVATE_KEY="$(terraform -chdir={{ infra_dir }} output -raw grant_private_key_pem)" \
                {{ tools }} grant sign --product "$product"
            ;;
        *) echo "Unknown grant command: {{ command }}"; exit 1 ;;
    esac

# Manage self-hosted model assets. Thin pass-through to `eigin-tools assets`.
# See the model-mirror runbook for the upload/promote procedure.
#   just assets upload --id <id> --source-dir <dir> --version <v> \
#     --origin-repo <repo> --origin-rev <sha> --endpoint <url> --region <r> \
#     --bucket <b> --access-key <k> --secret-key <s>
[doc('Manage self-hosted model assets (upload)')]
assets *args:
    {{ tools }} assets {{ args }}

# --- Run / Stop / Logs ---

# `run` is fire-and-forget for every target: it returns once the target is up,
# `logs` is where output shows up, `stop` ends it. The logic lives in the tools
# CLI; these recipes name the arguments and hand them over. Slots are quoted
# because a device can be called "Daniel's iPhone (2)".

[doc('Run a target (target: relay | web | ios | cli; cli runs in foreground). web: [site | gallery | app | contributor]. ios: `just run ios simulator [env]` / `just run ios device [device] [env]`')]
[positional-arguments]
run target="relay" *args:
    @target="$1"; shift; {{ tools }} run "$target" -- "$@"

[doc('Stop a detached target (target: relay | web; web: [site | gallery | app | contributor])')]
stop target="relay" mode="":
    @{{ tools }} stop {{ quote(target) }} {{ quote(mode) }}

[doc('Show target logs (target: relay | web | ios). web: [site | gallery | app | contributor]. ios: `just logs ios [simulator | device [name]] [env] [since] [--follow]`; since is 30s/10m/2h/7d or a date like 2026-09-02')]
[arg("follow", short="f", long="follow", value="true")]
[arg("since", long="since")]
logs target="relay" mode="" value="" env="" since="" follow="false":
    @{{ tools }} logs {{ quote(target) }} {{ quote(mode) }} {{ quote(value) }} {{ quote(env) }} \
        --since {{ quote(since) }} {{ if follow == "true" { "--follow" } else { "" } }}

[doc('Render showcase shots from the design gallery to design/assets/showcase (all, or the ids given)')]
showcase *ids:
    cd design/web && node scripts/showcase/cli.mjs {{ ids }}

[doc('Clean the iOS build and derived data')]
clean env="staging":
    #!/usr/bin/env bash
    scheme=$([ "{{ env }}" = "staging" ] && echo "EiginDev" || echo "Eigin")
    xcodebuild -project {{ ios_dir }}/Eigin-iOS.xcodeproj \
        -scheme "$scheme" -destination 'generic/platform=iOS Simulator' -derivedDataPath "{{ ios_dir }}/DerivedData" clean
    rm -rf {{ ios_dir }}/DerivedData {{ ios_dir }}/Build

# --- Infra ---

[doc('Manage infra (bootstrap | init | plan | deploy | migrate | token-key-status | token-key-replace | token-key-sweep | token-key-retire)')]
infra command env="staging":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ command }}" in
        bootstrap)
            # One-time: create the dedicated project + private, versioned state
            # bucket + scoped key. Uses local state. See the remote-state runbook.
            cd {{ infra_dir }}/bootstrap
            terraform init
            read -p "Create the remote Terraform state bucket? [y/N] " confirm && [ "$confirm" = "y" ] || exit 1
            terraform apply
            echo
            echo "Add these to your repo-root .env, then follow the runbook:"
            echo "  TFSTATE_ACCESS_KEY=$(terraform output -raw tfstate_access_key)"
            echo "  TFSTATE_SECRET_KEY=$(terraform output -raw tfstate_secret_key)"
            echo "  TFSTATE_REGION=$(terraform output -raw tfstate_region)"
            echo "Backend bucket: $(terraform output -raw tfstate_bucket_name)"
            ;;
        init)
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            cd {{ infra_dir }}
            # Init the backend first: a fresh worktree has no .terraform/, and
            # `workspace select` needs an initialized backend to run.
            terraform init && terraform workspace select -or-create {{ env }}
            ;;
        migrate)
            # One-time: copy local state to the remote backend. Migrates all
            # workspaces at once. Requires backend.tf. See the remote-state runbook.
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            cd {{ infra_dir }}
            terraform init -migrate-state
            ;;
        plan)
            if [ "{{ env }}" = production ]; then bash src/eigin_contributors/scripts/prepare-image.sh; fi
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            cd {{ infra_dir }}
            terraform workspace select -or-create {{ env }}
            terraform plan -var-file=environments/{{ env }}.tfvars
            ;;
        deploy)
            docker info > /dev/null 2>&1 || (echo "Docker daemon is not running. Start Docker Desktop and try again."; exit 1)
            if [ "{{ env }}" = "production" ]; then
                read -p "Deploy to production? [y/N] " confirm && [ "$confirm" = "y" ] || exit 1
            fi
            if [ "{{ env }}" = production ]; then bash src/eigin_contributors/scripts/prepare-image.sh; fi
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            cd {{ infra_dir }}
            terraform workspace select -or-create {{ env }}
            terraform apply -var-file=environments/{{ env }}.tfvars
            if [ "{{ env }}" = production ]; then
                cd ../..
                EIGIN_DEPLOY_HANDOFF=production {{ tools }} contributor after-apply
            fi
            ;;
        token-key-status)
            # Read-only: how many wallets are still on which token encryption key.
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select {{ env }} >/dev/null
            export DATABASE_URL="$(terraform -chdir={{ infra_dir }} output -raw database_url)"
            key="$(terraform -chdir={{ infra_dir }} output -raw token_encryption_key)"
            cargo run --quiet --release --manifest-path {{ relay_dir }}/Cargo.toml --bin rotate-key -- check --key "$key"
            ;;
        token-key-replace)
            # Deploy a new primary token key, keeping the current one as the decrypt
            # fallback. Refuses until the current key is saved as the secondary in .env.
            suffix=$(echo "{{ env }}" | tr '[:lower:]' '[:upper:]')
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select {{ env }} >/dev/null
            old="$(terraform -chdir={{ infra_dir }} output -raw token_encryption_key)"
            var="TOKEN_ENCRYPTION_SECONDARY_KEY_${suffix}"
            secondary="$({{ tools }} config secret TOKEN_ENCRYPTION_SECONDARY_KEY {{ env }})"
            if [ "$secondary" != "$old" ]; then
                echo "Add the current key to your repo-root .env as the secondary, then re-run:"
                echo "  ${var}=${old}"
                exit 1
            fi
            terraform -chdir={{ infra_dir }} apply -replace=module.relay.random_bytes.token_encryption_key -var-file=environments/{{ env }}.tfvars
            ;;
        token-key-sweep)
            # Re-encrypt every wallet onto the new key (dry-run, confirm, then verify).
            suffix=$(echo "{{ env }}" | tr '[:lower:]' '[:upper:]')
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select {{ env }} >/dev/null
            export DATABASE_URL="$(terraform -chdir={{ infra_dir }} output -raw database_url)"
            new="$(terraform -chdir={{ infra_dir }} output -raw token_encryption_key)"
            var="TOKEN_ENCRYPTION_SECONDARY_KEY_${suffix}"
            old="$({{ tools }} config secret TOKEN_ENCRYPTION_SECONDARY_KEY {{ env }})"
            if [ -z "$old" ]; then
                echo "No ${var} in .env — run 'just infra token-key-replace {{ env }}' first."
                exit 1
            fi
            bin="cargo run --quiet --release --manifest-path {{ relay_dir }}/Cargo.toml --bin rotate-key --"
            $bin sweep --new-key "$new" --old-key "$old" --dry-run
            read -p "Proceed with re-encryption? [y/N] " confirm && [ "$confirm" = "y" ] || exit 1
            $bin sweep --new-key "$new" --old-key "$old"
            $bin check --key "$new"
            ;;
        token-key-retire)
            # Drop the old key once the sweep has drained. Refuses until the secondary
            # is removed from .env, then redeploys.
            suffix=$(echo "{{ env }}" | tr '[:lower:]' '[:upper:]')
            var="TOKEN_ENCRYPTION_SECONDARY_KEY_${suffix}"
            # Capture separately: inside [ -n "$(…)" ] a tool failure is invisible to
            # set -e, and an empty result would wave this retire through.
            secondary="$({{ tools }} config secret TOKEN_ENCRYPTION_SECONDARY_KEY {{ env }})"
            if [ -n "$secondary" ]; then
                echo "Remove ${var} from your repo-root .env first, then re-run."
                exit 1
            fi
            docker info > /dev/null 2>&1 || (echo "Docker daemon is not running. Start Docker Desktop and try again."; exit 1)
            vars="$({{ tools }} config export tf-vars {{ env }})"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select {{ env }} >/dev/null
            terraform -chdir={{ infra_dir }} apply -var-file=environments/{{ env }}.tfvars
            ;;
        *)
            echo "Unknown infra command: {{ command }}"
            exit 1
            ;;
    esac

# Run the applicable MR checks locally; use --plan to preview.
[positional-arguments]
ci *args:
    python3 .buildkite/scripts/local_ci.py "$@"
