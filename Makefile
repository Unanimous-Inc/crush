TANDEM ?= tandem
BIN := bin/crush

build:
	mkdir -p bin
	$(TANDEM) build src/crush.tdm -o $(BIN)

test: build
	sh tests/roundtrip.sh $(BIN)

clean:
	rm -rf bin
