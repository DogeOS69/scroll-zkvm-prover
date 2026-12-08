set -euxo pipefail
#make build-guest-local 2>&1 | tee build.log
make build-guest 2>&1 | tee build.log
#GUEST_VERSION=0.5.2 
GPU=1 make test-e2e-batch 2>&1 | tee e2e.log
