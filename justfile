# `tools config` reads .env and renders it per consumer. Recipes capture an
# export block before eval, so a tool failure fails the recipe.

ios_dir   := "src/eigin_ios"

relay_dir := "src/eigin_relay"
infra_dir := "infra/scaleway"
log_dir   := "logs"
tools     := "cargo run --quiet --manifest-path tools/Cargo.toml --"

# --- Cross-cutting ---

[doc('Manage versions: show | sync | check')]
[positional-arguments]
version action *args:
    @{{ tools }} version "$@"

[doc('Generate all | ios [screenshots] | webapp | website | gallery [showcase [ids...] [--png]] | contributor | docs | sdk [apple|web|all|notices [--check]]')]
[positional-arguments]
generate *args:
    #!/usr/bin/env bash
    set -euo pipefail
    if (( $# == 0 )); then set -- all; fi
    case "$1" in
        ios|all)
            if (( $# > 1 )) && ! [[ $# == 2 && $1 == ios && $2 == screenshots ]]; then
                echo 'Expected all | ios [screenshots]' >&2; exit 1
            fi
            just _generate-project "$@"
            if [[ $1 == ios && $# == 1 ]]; then
                cd {{ ios_dir }}
                project=Eigin-iOS.xcodeproj
                xcodebuild -resolvePackageDependencies -project "$project" -scheme EiginDev -derivedDataPath DerivedData
                cp "$project/project.xcworkspace/xcshareddata/swiftpm/Package.resolved" Package.resolved
            fi ;;
        gallery)
            shift
            if (( $# )); then
                [[ $1 == showcase ]] || { echo 'Expected gallery [showcase [ids...] [--png]]' >&2; exit 1; }
                shift
                for id do
                    [[ $id != -* || $id == --png ]] || { echo 'Expected shot ids or --png' >&2; exit 1; }
                done
                [[ -x node_modules/.bin/playwright ]] || { echo 'Run npm ci and npx playwright install chromium' >&2; exit 1; }
                cd design/web
                node --experimental-strip-types scripts/showcase/cli.mjs "$@"
            else
                {{ tools }} generate gallery
            fi ;;
        *) {{ tools }} generate "$@" ;;
    esac

[private]
[positional-arguments]
_generate-project target action="":
    #!/usr/bin/env bash
    set -euo pipefail
    {{ tools }} check-prerequisites "$1"
    vars="$({{ tools }} config export ios)"
    eval "$vars"
    {{ tools }} generate "$1"
    if [[ $2 == screenshots ]]; then
        cd {{ ios_dir }}
        bundle exec fastlane ios screenshots env:staging
    fi

[doc('Configure: init [--force] | check | secret NAME --env ENV | export ios|contributors|relay|tf-vars [--env ENV]')]
[positional-arguments]
config action *args:
    @{{ tools }} config "$@"

[doc('Format a product or all products and shared tools')]
[positional-arguments]
format *args:
    @{{ tools }} format "$@"

[doc('Check a product or all products and shared tools')]
[positional-arguments]
lint *args:
    @{{ tools }} lint "$@"

[doc('Run screening evaluation, score saved predictions, or check the corpus')]
[positional-arguments]
eval target *args:
    #!/usr/bin/env bash
    set -euo pipefail
    if (( $# > 2 )); then echo 'Expected screening [--check-corpus | --tool-result | predictions]' >&2; exit 1; fi
    target=$1 input=${2:-}
    case "$target" in
        screening)
            if [[ "$input" == "--check-corpus" ]]; then
                python3 -B tools/evals/screening/run.py --check-corpus
            elif [[ "$input" == "--tool-result" ]]; then
                cargo run --quiet --offline --locked --manifest-path tools/Cargo.toml --example screening-predict -- --tool-result
            elif [[ "$input" == --* ]]; then
                echo 'Expected screening [--check-corpus | --tool-result | predictions]' >&2; exit 1
            elif [[ -n "$input" ]]; then
                python3 -B tools/evals/screening/run.py -- "$input"
            else
                cargo run --quiet --offline --locked --manifest-path tools/Cargo.toml --example screening-predict \
                    | python3 -B tools/evals/screening/run.py -- -
            fi
            ;;
        *) echo "Expected screening, got $target" >&2; exit 1 ;;
    esac

[doc('Scan dependencies, Relay image and infrastructure: all | deps | image | config')]
[positional-arguments]
security *args:
    @{{ tools }} security "$@"

[doc('Install managed Git hooks: install')]
[positional-arguments]
hooks action *args:
    @if [ "$#" = 1 ] && [ "$1" = install ]; then {{ tools }} hooks install; else echo 'Expected hooks install' >&2; exit 1; fi

# --- Test ---

[private]
_test-ios env="staging" verbose="false" selector="": (_generate-project "ios") (_test-ios-generated env verbose selector)

[private]
_test-ios-generated env verbose selector="":
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z ${IOS_TEST_DESTINATION:-} ]]; then
        args=(--env {{ quote(env) }} --selector {{ quote(selector) }})
        if [ {{ quote(verbose) }} = "true" ]; then args+=(--verbose); fi
        {{ tools }} test ios "${args[@]}"
        exit $?
    fi
    scheme=$([ {{ quote(env) }} = "staging" ] && echo "EiginDev" || echo "Eigin")
    args=(-project "{{ ios_dir }}/Eigin-iOS.xcodeproj"
        -scheme "$scheme" -destination "$IOS_TEST_DESTINATION"
        -derivedDataPath "${IOS_TEST_DERIVED_DATA:-{{ ios_dir }}/DerivedData}" -onlyUsePackageVersionsFromResolvedFile -skipMacroValidation
        -skip-testing:EiginTests/ProviderIntegrationTests)
    if [[ -n {{ quote(selector) }} ]]; then args+=("-only-testing:"{{ quote(selector) }}); fi
    if [[ -n ${IOS_TEST_JOBS:-} ]]; then args+=(-jobs "$IOS_TEST_JOBS"); fi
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
[arg("env", long="env")]
[positional-arguments]
[doc('Test all | ios [selector] | relay [postgres] | sdk [rust|apple|web] | cli | website [e2e] | webapp | gallery | contributor [postgres]')]
test env="" verbose="false" *args:
    #!/usr/bin/env bash
    set -euo pipefail
    env=$1 verbose=$2; shift 2
    if (( $# == 0 )); then set -- all; fi
    if [[ -n $env && $1 != ios && $1 != all ]] || ! [[ ${env:-staging} =~ ^(staging|production)$ ]]; then
        echo 'Only ios and all accept --env staging|production' >&2; exit 1
    fi
    case "$1" in
        ios)
            if (( $# > 2 )) || [[ ${2:-} =~ ^(unit|staging|production)$ ]]; then echo 'Expected ios [selector] [--env ENV]' >&2; exit 1; fi
            just _test-ios "${env:-staging}" "$verbose" "${2:-}" ;;
        relay|contributor)
            if (( $# == 2 )) && [[ $2 == postgres ]]; then just "_test-$1-postgres"
            elif (( $# > 1 )); then echo "Expected $1 [postgres]" >&2; exit 1
            elif [[ $1 == relay ]]; then just _test-relay "$verbose"
            else just _workspace contributor test; fi ;;
        sdk)
            if (( $# == 1 )); then just _test-sdk
            elif (( $# == 2 )) && [[ $2 =~ ^(rust|apple|web)$ ]]; then just "_test-sdk-$2"
            else echo 'Expected sdk [rust|apple|web]' >&2; exit 1; fi ;;
        website|webapp|gallery|cli|all)
            if [[ $1 == website && $# == 2 && $2 == e2e ]]; then just _workspace website test:e2e; exit; fi
            if (( $# > 1 )); then echo 'Only website accepts e2e' >&2; exit 1; fi
            case "$1" in
                all)
                    just _test-ios "${env:-staging}" "$verbose"
                    just _test-relay "$verbose"
                    just _test-sdk-rust
                    just _check-sdk-apple
                    just _test-cli
                    just _workspace all test ;;
                cli) just _test-cli ;;
                *) just _workspace "$1" test ;;
            esac ;;
        *) echo 'Expected all | ios | relay | sdk | cli | website | webapp | gallery | contributor' >&2; exit 1 ;;
    esac

[private]
_workspace product script:
    #!/usr/bin/env bash
    set -euo pipefail
    product={{ quote(product) }} script={{ quote(script) }}
    [[ -x node_modules/.bin/vite ]] || { echo 'Run npm ci at the repository root' >&2; exit 1; }
    case "$product" in
        all)
            {{ tools }} generate webapp
            npm run "$script" --workspaces --if-present ;;
        *)
            case "$product" in
                website) workspace=website ;;
                webapp) workspace=app ;;
                gallery) workspace=ui ;;
                contributor) workspace=contributors ;;
                *) exit 1 ;;
            esac
            {{ tools }} generate "$product"
            # Playwright previews a static build, including on a clean checkout.
            if [[ $script == test:e2e ]]; then npm run build --workspace "@eigin/$workspace"; fi
            npm run "$script" --workspace "@eigin/$workspace" ;;
    esac
    if [[ $script == test && ( $product == contributor || $product == all ) ]]; then
        npm run test:content --workspace @eigin/contributors
    fi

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
    @test -x node_modules/.bin/vite || { echo "Run npm ci at the repository root" >&2; exit 1; }
    {{ tools }} generate contributor
    bash src/eigin_contributors/scripts/test-postgres.sh

# --- Build ---

[private]
_build-ios env="staging" verbose="false": (_generate-project "ios")
    #!/usr/bin/env bash
    scheme=$([ {{ quote(env) }} = "staging" ] && echo "EiginDev" || echo "Eigin")
    if [ "{{ verbose }}" = "true" ]; then
        xcodebuild -project "{{ ios_dir }}/Eigin-iOS.xcodeproj" \
            -scheme "$scheme" -destination 'generic/platform=iOS Simulator' -derivedDataPath "{{ ios_dir }}/DerivedData" -onlyUsePackageVersionsFromResolvedFile -skipMacroValidation build
    else
        {{ tools }} exec --log "{{ log_dir }}/ios-build.log" --label "Building Eigin for iOS" -- \
            xcodebuild -project "{{ ios_dir }}/Eigin-iOS.xcodeproj" \
                -scheme "$scheme" -destination 'generic/platform=iOS Simulator' -derivedDataPath "{{ ios_dir }}/DerivedData" -onlyUsePackageVersionsFromResolvedFile -skipMacroValidation build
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
[arg("env", long="env")]
[positional-arguments]
[doc('Build all | ios | relay | website | webapp | gallery | contributor | sdk [native|wasm] | cli | docs')]
build env="" verbose="false" *args:
    #!/usr/bin/env bash
    set -euo pipefail
    env=$1 verbose=$2; shift 2
    if (( $# == 0 )); then set -- all; fi
    if [[ -n $env && $1 != ios && $1 != all ]] || ! [[ ${env:-staging} =~ ^(staging|production)$ ]]; then
        echo 'Only ios and all accept --env staging|production' >&2; exit 1
    fi
    if (( $# > 1 )); then
        if [[ $1 == sdk && $# == 2 && $2 =~ ^(native|wasm)$ ]]; then {{ tools }} build-sdk "$2"; exit; fi
        echo 'Only sdk accepts a build variant: native | wasm' >&2; exit 1
    fi
    case "$1" in
        all)
            just _build-ios "${env:-staging}" "$verbose"
            just _build-relay "$verbose"
            just _workspace all build
            just _build-sdk
            just _build-cli
            just _build-docs ;;
        ios) just _build-ios "${env:-staging}" "$verbose" ;;
        relay) just _build-relay "$verbose" ;;
        website|webapp|gallery|contributor) just _workspace "$1" build ;;
        sdk|cli|docs) just "_build-$1" ;;
        *) echo 'Expected all | ios | relay | website | webapp | gallery | contributor | sdk | cli | docs' >&2; exit 1 ;;
    esac

[private]
_build-docs:
    @command -v mdbook >/dev/null && command -v mdbook-mermaid >/dev/null || { echo 'Install docs tools: cargo install mdbook mdbook-mermaid' >&2; exit 1; }
    {{ tools }} generate docs
    cd docs && mdbook build

[private]
_build-sdk:
    {{ tools }} build-sdk

[private]
_build-cli:
    cargo +1.99.1 build --locked --manifest-path src/eigin_cli/Cargo.toml

[private]
_test-sdk: _check-sdk-prerequisites _test-sdk-rust _test-sdk-apple _test-sdk-web

[private]
_check-sdk-prerequisites:
    {{ tools }} check-prerequisites sdk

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
        echo "Apple SDK checks require macOS. Install Xcode and select it with xcode-select." >&2
        exit 1
    fi
    {{ tools }} generate sdk apple
    just _check-sdk-apple

[private]
_check-sdk-apple:
    {{ tools }} check-sdk-bindings apple
    swift test --package-path src/eigin_sdk/apple/EiginSDK

[private]
_test-sdk-web:
    {{ tools }} generate sdk web
    npm test --workspace @eigin/sdk

# --- Release ---

[arg("env", long="env")]
[positional-arguments]
[doc('Publish ios testflight|metadata|iap|screenshots --env staging|production or website --env production')]
release target env="" *args:
    #!/usr/bin/env bash
    set -euo pipefail
    target=$1 environment=$2 release_track=${3:-}
    case "$environment" in staging|production) ;; *) echo 'Required: --env staging|production' >&2; exit 1 ;; esac
    if [[ $target == website && $environment == production && $# == 2 ]]; then
        vars="$({{ tools }} config export tf-vars --env production)"
        eval "$vars"
        {{ tools }} website release
        exit 0
    fi
    [[ $target == ios && $# == 3 ]] || { echo 'Expected ios TRACK --env ENV or website --env production' >&2; exit 1; }
    case "$release_track" in
        testflight) lane=beta ;;
        metadata) lane=sync_metadata ;;
        iap) lane=sync_iap ;;
        screenshots) lane=sync_screenshots ;;
        *) echo 'Expected testflight | metadata | iap | screenshots' >&2; exit 1 ;;
    esac
    just _generate-project ios
    {{ tools }} version check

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

[arg("env", long="env")]
[arg("local", long="local", value="true")]
[positional-arguments]
[doc('Grant keys: keygen | sign [product] (--local | --env staging|production)')]
grant action env="" local="false" *args:
    #!/usr/bin/env bash
    set -euo pipefail
    grant_dir="{{ relay_dir }}/config/grant"
    product=${4:-eigin.credits.v1.grant.500}
    if [[ $1 == keygen && $# == 3 && -z $2 && $3 == false ]]; then
        {{ tools }} grant keygen --out-dir "$grant_dir"
    elif [[ $1 == sign && $# -le 4 && $3 == true && -z $2 ]]; then
        [[ -f $grant_dir/grant_private.pem ]] || { echo 'Run just grant keygen first.' >&2; exit 1; }
        {{ tools }} grant sign --private-key "$grant_dir/grant_private.pem" --product "$product"
    elif [[ $1 == sign && $# -le 4 && $3 == false && $2 =~ ^(staging|production)$ ]]; then
        vars="$({{ tools }} config export tf-vars --env "$2")"
        eval "$vars"
        terraform -chdir={{ infra_dir }} workspace select "$2" >/dev/null
        key="$(terraform -chdir={{ infra_dir }} output -raw grant_private_key_pem)"
        GRANT_PRIVATE_KEY="$key" {{ tools }} grant sign --product "$product"
    else
        echo 'Expected keygen | sign [product] (--local | --env staging|production)' >&2; exit 1
    fi

[doc('Upload a self-hosted model: upload [options]')]
[positional-arguments]
model action *args:
    @{{ tools }} assets "$@"

# --- Run / Stop / Logs ---

[doc('Start relay | ios simulator|device [name] [--env ENV] | website | gallery | webapp | contributor | docs | cli [args...] (foreground)')]
[positional-arguments]
run target *args:
    @target="$1"; shift; {{ tools }} run "$target" -- "$@"

[doc('Stop relay | website | gallery | webapp | contributor | docs')]
[positional-arguments]
stop target *args:
    @{{ tools }} stop "$@"

[doc('Logs for relay | ios [simulator|device [name]] [--env ENV] | website | gallery | webapp | contributor | docs; [--since 10m] [-f|--follow]')]
[positional-arguments]
logs target *args:
    @{{ tools }} logs "$@"

# --- Infra ---

[doc('Manage infra (--env required except bootstrap): (bootstrap | init | plan | deploy | migrate | token-key-status | token-key-replace | token-key-sweep | token-key-retire)')]
[arg("env", long="env")]
[positional-arguments]
infra command env="" *args:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ $# != 2 ]] || { [[ $1 == bootstrap ]] && [[ -n $2 ]]; } || { [[ $1 != bootstrap ]] && ! [[ $2 =~ ^(staging|production)$ ]]; }; then
        echo 'Expected bootstrap or ACTION --env staging|production' >&2; exit 1
    fi
    environment=$2
    case "$1" in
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
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            cd {{ infra_dir }}
            # Init the backend first: a fresh worktree has no .terraform/, and
            # `workspace select` needs an initialized backend to run.
            terraform init && terraform workspace select -or-create $environment
            ;;
        migrate)
            # One-time: copy local state to the remote backend. Migrates all
            # workspaces at once. Requires backend.tf. See the remote-state runbook.
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            cd {{ infra_dir }}
            terraform init -migrate-state
            ;;
        plan)
            if [ "$environment" = production ]; then bash src/eigin_contributors/scripts/prepare-image.sh; fi
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            cd {{ infra_dir }}
            terraform workspace select -or-create $environment
            terraform plan -var-file=environments/$environment.tfvars
            ;;
        deploy)
            docker info > /dev/null 2>&1 || (echo "Docker daemon is not running. Start Docker Desktop and try again."; exit 1)
            if [ "$environment" = "production" ]; then
                read -p "Deploy to production? [y/N] " confirm && [ "$confirm" = "y" ] || exit 1
            fi
            if [ "$environment" = production ]; then bash src/eigin_contributors/scripts/prepare-image.sh; fi
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            cd {{ infra_dir }}
            terraform workspace select -or-create $environment
            terraform apply -var-file=environments/$environment.tfvars
            if [ "$environment" = production ]; then
                cd ../..
                EIGIN_DEPLOY_HANDOFF=production {{ tools }} contributor after-apply
            fi
            ;;
        token-key-status)
            # Read-only: how many wallets are still on which token encryption key.
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select $environment >/dev/null
            export DATABASE_URL="$(terraform -chdir={{ infra_dir }} output -raw database_url)"
            key="$(terraform -chdir={{ infra_dir }} output -raw token_encryption_key)"
            cargo run --quiet --release --manifest-path {{ relay_dir }}/Cargo.toml --bin rotate-key -- check --key "$key"
            ;;
        token-key-replace)
            # Deploy a new primary token key, keeping the current one as the decrypt
            # fallback. Refuses until the current key is saved as the secondary in .env.
            suffix=$(echo "$environment" | tr '[:lower:]' '[:upper:]')
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select $environment >/dev/null
            old="$(terraform -chdir={{ infra_dir }} output -raw token_encryption_key)"
            var="TOKEN_ENCRYPTION_SECONDARY_KEY_${suffix}"
            secondary="$({{ tools }} config secret TOKEN_ENCRYPTION_SECONDARY_KEY --env "$environment")"
            if [ "$secondary" != "$old" ]; then
                echo "Add the current key to your repo-root .env as the secondary, then re-run:"
                echo "  ${var}=${old}"
                exit 1
            fi
            terraform -chdir={{ infra_dir }} apply -replace=module.relay.random_bytes.token_encryption_key -var-file=environments/$environment.tfvars
            ;;
        token-key-sweep)
            # Re-encrypt every wallet onto the new key (dry-run, confirm, then verify).
            suffix=$(echo "$environment" | tr '[:lower:]' '[:upper:]')
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select $environment >/dev/null
            export DATABASE_URL="$(terraform -chdir={{ infra_dir }} output -raw database_url)"
            new="$(terraform -chdir={{ infra_dir }} output -raw token_encryption_key)"
            var="TOKEN_ENCRYPTION_SECONDARY_KEY_${suffix}"
            old="$({{ tools }} config secret TOKEN_ENCRYPTION_SECONDARY_KEY --env "$environment")"
            if [ -z "$old" ]; then
                echo "No ${var} in .env — run 'just infra token-key-replace --env $environment' first."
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
            suffix=$(echo "$environment" | tr '[:lower:]' '[:upper:]')
            var="TOKEN_ENCRYPTION_SECONDARY_KEY_${suffix}"
            # Capture separately: inside [ -n "$(…)" ] a tool failure is invisible to
            # set -e, and an empty result would wave this retire through.
            secondary="$({{ tools }} config secret TOKEN_ENCRYPTION_SECONDARY_KEY --env "$environment")"
            if [ -n "$secondary" ]; then
                echo "Remove ${var} from your repo-root .env first, then re-run."
                exit 1
            fi
            docker info > /dev/null 2>&1 || (echo "Docker daemon is not running. Start Docker Desktop and try again."; exit 1)
            vars="$({{ tools }} config export tf-vars --env "$environment")"
            eval "$vars"
            terraform -chdir={{ infra_dir }} workspace select $environment >/dev/null
            terraform -chdir={{ infra_dir }} apply -var-file=environments/$environment.tfvars
            ;;
        *)
            echo "Unknown infra command: $1 (see just --list)"
            exit 1
            ;;
    esac

# Run the applicable MR checks locally; use --plan to preview.
[positional-arguments]
ci *args:
    python3 .buildkite/scripts/local_ci.py "$@"
