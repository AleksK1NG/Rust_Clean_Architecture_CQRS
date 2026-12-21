.DEFAULT_GOAL := help

COMPOSE := docker compose
COMPOSE_FULL := docker compose -f docker-compose.full.yml
COMPOSE_PROJECT ?= rust_clean_orders
export COMPOSE_PROJECT_NAME := $(COMPOSE_PROJECT)
export COMPOSE_IGNORE_ORPHANS := True
PROFILES := --profile search --profile observability
PORT ?= 8080
SEARCH ?= false

CARGO_RUN := APP__LOGGING__FORMAT=text cargo run --locked --bin orders_service

# Show the common workflows first. Section headings and descriptions come from the rules below.
.PHONY: help
help:
	@printf '%s\n' 'Orders Microservice' '===================' '' 'Quick start' \
		'  make docker-compose up    Start all dependencies, then run Orders from your IDE' \
		'  make docker-compose down  Stop dependencies and keep data' \
		'  make local-up             Run Orders with Cargo without search' \
		'  make docker-up-search     Run Orders and all dependencies in Docker' \
		'  make k8s-up               Deploy the application to Minikube'
	@awk '/^##@ / { printf "\n%s\n", substr($$0, 5) } \
		/^## / { description = substr($$0, 4); next } \
		/^[a-z0-9-]+:/ && description { sub(/:.*/, ""); printf "  make %-17s %s\n", $$0, description; description = "" }' $(MAKEFILE_LIST)
	@printf '%s\n' '' 'Examples' \
		'  make smoke PORT=18080' \
		'  make smoke-search PORT=18080' \
		'  make pg-psql PG_NODE=pg-node-2' \
		'  make k8s-up SEARCH=true' \
		'  make k8s-smoke SEARCH=true'

##@ IDE development
.PHONY: ide-up ide-up-search ide-down ide-ps ide-logs

IDE_HINTS = printf '%s\n' 'Dependencies are ready.' '' 'Run Orders from your IDE:' \
		'  Binary:             orders_service' \
		'  Entry point:        src/main.rs' \
		'  Working directory:  repository root' \
		'  Swagger UI:         http://127.0.0.1:8080/swagger-ui/' \
		'  Health check:       http://127.0.0.1:8080/ready' \
		'  Stop dependencies:  make docker-compose down'

.PHONY: dependencies dependencies-search
dependencies:
	$(COMPOSE) up --build -d --wait

dependencies-search:
	$(COMPOSE) $(PROFILES) up --build -d --wait

## Start all IDE dependencies and stop the Docker copy of Orders
ide-up: dependencies-search
	$(COMPOSE_FULL) $(PROFILES) stop app
	@$(IDE_HINTS)

## Stop dependencies and preserve volumes
ide-down:
	$(COMPOSE) $(PROFILES) down

## Show dependency containers
ide-ps:
	$(COMPOSE) $(PROFILES) ps

## Follow dependency logs
ide-logs:
	$(COMPOSE) $(PROFILES) logs -f

##@ Local development (Cargo)
.PHONY: local-up local-up-search local-down

## Run Orders on port 8080 without search or telemetry
local-up: dependencies
	APP__ELASTICSEARCH__ENABLED=false APP__OTEL__ENABLED=false $(CARGO_RUN)

## Run Orders with search and observability
local-up-search: dependencies-search
	APP__ELASTICSEARCH__ENABLED=true APP__OTEL__ENABLED=true $(CARGO_RUN)

## Stop dependencies after stopping Cargo with Ctrl+C
local-down: ide-down

##@ Docker Compose
.PHONY: docker-up docker-up-search docker-down docker-ps docker-logs docker-build

## Run Orders in Docker without search or telemetry on port 18080
docker-up:
	$(COMPOSE_FULL) up --build -d --wait
	@printf '%s\n' "Swagger UI: http://127.0.0.1:$${ORDERS_APP_PORT:-18080}/swagger-ui/"

## Run the full stack with search and observability
docker-up-search:
	ORDERS_SEARCH_ENABLED=true ORDERS_OTEL_ENABLED=true $(COMPOSE_FULL) $(PROFILES) up --build -d --wait
	@printf '%s\n' "Swagger UI: http://127.0.0.1:$${ORDERS_APP_PORT:-18080}/swagger-ui/"
	@printf '%s\n' 'Grafana:    http://127.0.0.1:13000/' \
		"Kibana:     http://127.0.0.1:$${ORDERS_KIBANA_PORT:-15601}/" \
		'Prometheus: http://127.0.0.1:19090/'

## Stop all containers and preserve volumes
docker-down:
	$(COMPOSE_FULL) $(PROFILES) down

## Show container status
docker-ps:
	$(COMPOSE_FULL) $(PROFILES) ps

## Follow application and dependency logs
docker-logs:
	$(COMPOSE_FULL) $(PROFILES) logs -f

## Build application and mock images
docker-build:
	$(COMPOSE_FULL) build app catalog-mock

##@ Build
.PHONY: build

## Build the entire Rust workspace
build:
	cargo build --workspace

##@ Code quality
.PHONY: fmt lint

## Format all Rust source files
fmt:
	cargo fmt --all

## Check formatting and run Clippy with warnings as errors
lint:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

##@ Testing
.PHONY: test test-integration test-all smoke smoke-search

## Run workspace tests and doctests without Docker
test:
	cargo test --workspace --locked --features telemetry-tonic/metrics,service-telemetry/tonic

## Run integration tests using Docker
test-integration:
	cargo test --locked --features container-tests --test container

## Run both test suites (requires Docker)
test-all: test test-integration

## Verify the order lifecycle on PORT (default 8080)
smoke:
	./deploy/scripts/smoke.sh $(PORT)

## Also verify refunds and Elasticsearch search
smoke-search:
	SMOKE_SEARCH=true ./deploy/scripts/smoke.sh $(PORT)

##@ Code coverage
.PHONY: coverage coverage-open

coverage: export CARGO_TARGET_DIR := $(CURDIR)/target/llvm-cov-target
coverage: export CARGO_LLVM_COV_TARGET_DIR := $(CURDIR)/target/llvm-cov-target
## Generate HTML coverage using Docker and cargo-llvm-cov
coverage:
	cargo llvm-cov --workspace --all-features --locked --ignore-filename-regex '/tests/' --html --output-dir target/llvm-cov
	cargo llvm-cov report --workspace --ignore-filename-regex '/tests/' --summary-only --json --output-path target/llvm-cov/summary.json
	python3 tests/coverage_by_package.py target/llvm-cov/summary.json

## Open the existing coverage report in your browser
coverage-open:
	@test -s "$(CURDIR)/target/llvm-cov/html/index.html" || { printf '%s\n' 'No coverage report found. Run make coverage first.' >&2; exit 1; }
	@case "$$(uname -s)" in \
		Darwin) open "$(CURDIR)/target/llvm-cov/html/index.html" ;; \
		Linux) xdg-open "$(CURDIR)/target/llvm-cov/html/index.html" ;; \
		*) printf '%s\n' 'Opening the report automatically requires macOS or Linux.' >&2; exit 1 ;; \
	esac

##@ Dependencies
.PHONY: deps-check deps-upgrade

## Preview dependency upgrades using cargo-edit
deps-check:
	cargo upgrade --incompatible --dry-run

## Update manifests and Cargo.lock, including major versions
deps-upgrade:
	cargo upgrade --incompatible
	cargo update

##@ PostgreSQL (Docker Compose)
.PHONY: pg-status pg-psql pg-failover pg-rejoin

PG_NODE ?= pg-node-1

## Show primary, standby and replication status
pg-status:
	@for node in pg-node-1 pg-node-2; do printf '%s: ' "$$node"; $(COMPOSE) exec -T "$$node" psql -U orders -d orders -Atqc "SELECT CASE WHEN pg_is_in_recovery() THEN 'standby' ELSE 'primary' END" 2>/dev/null || echo "unavailable"; done
	@for node in pg-node-1 pg-node-2; do $(COMPOSE) exec -T "$$node" psql -U orders -d orders -c "SELECT application_name, state, sync_state, replay_lag FROM pg_stat_replication WHERE NOT pg_is_in_recovery()" 2>/dev/null || true; done

## Open psql on PG_NODE (default pg-node-1)
pg-psql:
	$(COMPOSE) exec $(PG_NODE) psql -U orders -d orders

## Stop the primary, promote the standby and switch PgBouncer
pg-failover:
	deploy/postgres/compose-failover.sh failover

## Replace the former primary's data with a copy of the new primary
pg-rejoin:
	deploy/postgres/compose-failover.sh rejoin

##@ Minikube - Lifecycle
.PHONY: k8s-up k8s-start k8s-stop k8s-down k8s-delete k8s-off

K8S_PROFILE ?= orders
K8S_NS ?= orders
# Resources for Orders, PostgreSQL, Kafka, optional search and observability.
MINIKUBE_CPUS ?= 10
MINIKUBE_MEMORY ?= 24g
MINIKUBE_DISK ?= 60g
CNPG_OPERATOR_CHART_VERSION ?= 0.29.1
KUBECTL = kubectl --context $(K8S_PROFILE) -n $(K8S_NS)
HELM = helm --kube-context $(K8S_PROFILE)
K8S_PG_PRIMARY = $$($(KUBECTL) get cluster orders-pg -o jsonpath='{.status.currentPrimary}')

## Create the cluster and deploy Orders (SEARCH=true enables search)
k8s-up: k8s-start k8s-operator k8s-postgres k8s-build k8s-deploy

## Start the Minikube profile
k8s-start:
	minikube status -p $(K8S_PROFILE) > /dev/null 2>&1 || minikube start -p $(K8S_PROFILE) --keep-context --driver=docker --container-runtime=docker --cpus=$(MINIKUBE_CPUS) --memory=$(MINIKUBE_MEMORY) --disk-size=$(MINIKUBE_DISK) --addons=metrics-server

## Stop port forwarding and Minikube, preserving data
k8s-stop:
	-pkill -f deploy/k8s/port-forward.sh
	minikube stop -p $(K8S_PROFILE)

## Delete the application namespace and database, keeping Minikube
k8s-down:
	-$(HELM) uninstall orders --namespace $(K8S_NS) --wait
	-$(KUBECTL) delete pooler,cluster --all --wait
	kubectl --context $(K8S_PROFILE) delete namespace $(K8S_NS) --ignore-not-found --wait

## Delete the entire Minikube profile and its data
k8s-delete:
	minikube delete -p $(K8S_PROFILE)

## Stop port forwarding and delete the profile and its data
k8s-off:
	-pkill -f deploy/k8s/port-forward.sh
	minikube delete -p $(K8S_PROFILE)

##@ Minikube - Deployment
.PHONY: k8s-operator k8s-postgres k8s-build k8s-deploy k8s-redeploy k8s-images k8s-lint

## Install or upgrade the CloudNativePG operator
k8s-operator:
	$(HELM) upgrade --install cnpg cloudnative-pg --repo https://cloudnative-pg.github.io/charts --version $(CNPG_OPERATOR_CHART_VERSION) --namespace cnpg-system --create-namespace --wait
	kubectl --context $(K8S_PROFILE) -n cnpg-system wait pod -l app.kubernetes.io/name=cloudnative-pg --for=condition=Ready --timeout=5m

## Deploy PostgreSQL and PgBouncer
k8s-postgres:
	kubectl --context $(K8S_PROFILE) create namespace $(K8S_NS) --dry-run=client -o yaml | kubectl --context $(K8S_PROFILE) apply -f -
	$(KUBECTL) apply -f deploy/k8s/postgres/orders-pg.yaml
	$(KUBECTL) wait cluster/orders-pg --for=condition=Ready --timeout=10m
	$(KUBECTL) rollout status deployment/orders-pg-pooler-rw --timeout=5m

## Build application and mock images inside Minikube
k8s-build:
	eval $$(minikube -p $(K8S_PROFILE) docker-env) && docker build -t rust-clean-orders:local . && docker build -t rust-clean-orders-mocks:local deploy/mocks

## Install or upgrade the Helm release
k8s-deploy:
	$(HELM) upgrade --install orders deploy/helm/orders --namespace $(K8S_NS) --create-namespace --set search.enabled=$(SEARCH) --wait --timeout 10m

## Rebuild images and restart Orders
k8s-redeploy: k8s-build
	$(KUBECTL) rollout restart deployment/orders
	$(KUBECTL) rollout status deployment/orders --timeout=5m

## Inspect running and locally built Orders images
k8s-images:
	$(KUBECTL) get pod -l app.kubernetes.io/name=orders -o custom-columns='POD:.metadata.name,STARTED:.status.startTime,IMAGE_ID:.status.containerStatuses[0].imageID'
	minikube -p $(K8S_PROFILE) ssh "docker image inspect rust-clean-orders:local --format '{{.Id}}  {{.Created}}'"

## Validate and render the Helm chart
k8s-lint:
	helm lint deploy/helm/orders
	helm template orders deploy/helm/orders --namespace $(K8S_NS) > /dev/null

##@ Minikube - Operations
.PHONY: k8s-status k8s-logs k8s-forward k8s-smoke

## Show database resources, pods, services and volumes
k8s-status:
	$(KUBECTL) get cluster,pooler,pods,svc,pvc -o wide

## Follow Orders logs
k8s-logs:
	$(KUBECTL) logs -f -l app.kubernetes.io/name=orders --prefix --tail=100 --max-log-requests=10

## Forward service ports to localhost until Ctrl+C
k8s-forward:
	K8S_PROFILE=$(K8S_PROFILE) K8S_NS=$(K8S_NS) deploy/k8s/port-forward.sh

## Verify Orders using temporary port forwarding
k8s-smoke:
	K8S_PROFILE=$(K8S_PROFILE) K8S_NS=$(K8S_NS) SMOKE_SEARCH=$(SEARCH) deploy/k8s/smoke.sh

##@ Minikube - PostgreSQL
.PHONY: k8s-pg-status k8s-pg-roles k8s-psql k8s-pg-password k8s-failover

## Show cluster and replication status
k8s-pg-status:
	$(KUBECTL) get cluster orders-pg -o custom-columns='CLUSTER:.metadata.name,INSTANCES:.status.instances,READY:.status.readyInstances,PRIMARY:.status.currentPrimary,PHASE:.status.phase'
	$(KUBECTL) exec $(K8S_PG_PRIMARY) -c postgres -- psql -U postgres -c "SELECT application_name, state, sync_state, replay_lag FROM pg_stat_replication"

## Show primary and standby pods
k8s-pg-roles:
	$(KUBECTL) get pod -l cnpg.io/cluster=orders-pg -L cnpg.io/instanceRole

## Connect to the current primary
k8s-psql:
	$(KUBECTL) exec -it $(K8S_PG_PRIMARY) -c postgres -- psql -U postgres -d orders

## Print the local database owner's password
k8s-pg-password:
	@$(KUBECTL) get secret orders-pg-app -o jsonpath='{.data.password}' | base64 -d; echo

## Delete the primary pod to simulate failure
k8s-failover:
	@primary=$(K8S_PG_PRIMARY); test -n "$$primary" && $(KUBECTL) delete pod "$$primary" --wait=false

# Compatibility aliases for existing scripts.
.PHONY: infra-up infra-down run run-search up up-search down ps logs
infra-up: ide-up
infra-down: ide-down
run: local-up
run-search: local-up-search
ide-up-search: ide-up
up-search: docker-up-search

# Make treats "docker-compose up" as two goals. Keep standalone up/down aliases.
.PHONY: docker-compose
ifeq ($(MAKECMDGOALS),docker-compose up)
docker-compose: ide-up
up: ; @:
else ifeq ($(MAKECMDGOALS),docker-compose down)
docker-compose: ide-down
down: ; @:
else
docker-compose:
	@echo 'Usage: make docker-compose up | make docker-compose down' >&2
	@exit 2
up: docker-up
down: docker-down
endif
ps: docker-ps
logs: docker-logs
