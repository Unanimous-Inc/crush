TANDEM ?= tandem
BIN := bin/crush

build:
	mkdir -p bin
	$(TANDEM) build src/main.tdm -o $(BIN)

package: build
	sh packaging/package.sh $(BIN)

test: build
	sh tests/roundtrip.sh $(BIN)
	sh tests/multi.sh $(BIN)
	sh tests/opts.sh $(BIN)
	sh tests/level.sh $(BIN)
	sh tests/select.sh $(BIN)
	sh tests/meta.sh $(BIN)
	sh tests/stream.sh $(BIN)
	sh tests/cli.sh $(BIN)
	sh tests/install.sh $(BIN)
	sh tests/loki-package.sh
	sh tests/workflow.sh
	$(TANDEM) build tests/crush.tdm -o bin/crush-test
	./bin/crush-test
	sh tests/rans.sh
	sh tests/bwt.sh
	sh tests/cdc.sh
	sh tests/deflate.sh $(BIN)

clean:
	rm -rf bin
