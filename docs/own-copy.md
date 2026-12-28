# Hand out your own copy

Give your team the command and the packages for Python, Node.js, R and Rust from a folder on your own network. Each part installs with one line, by `curl`, `pip`, `npm`, R or Cargo. You need a web server that hands out files, and nothing else.

## Build the pieces

Start from a clean checkout, and use the same commit on every machine. Run both lines once for each platform your team has. The platforms are `linux-x86_64`, `linux-aarch64`, `darwin-arm64` and `darwin-x86_64`. The two for Linux need Docker, and the two for macOS need a Mac with Rust and [uv](https://docs.astral.sh/uv/). All need Python 3.11 or later.

```sh
python3 release/build.py --platform linux-x86_64 --out pieces
python3 release/build_packages.py build --platform linux-x86_64 --out pieces
```

If you used several machines, copy everything in `pieces` into one folder. Then make the parts that are the same everywhere, on a machine with Node.js, R and Rust. Name each platform that you built:

```sh
python3 release/build_packages.py join --platform linux-x86_64 --platform darwin-arm64 pieces
```

## Make the folder

`--address` is where people will find the folder, and `--service` is the service that the parts should ask. Leave `--service` out to ask `https://hgvs.sh`.

```sh
python3 release/own_copy.py pieces --platform linux-x86_64 --platform darwin-arm64 \
  --address https://files.example.org/hgvs --service https://hgvs.example.org --out hgvs
```

It stops if a piece is missing, isn't what its checksum says, or comes from another commit than the rest. The folder holds the pieces, `SHA256SUMS`, `install.sh` and `index.html`.

## Hand it out

Let your web server hand out the folder at that address, with `index.html` as its page. To try it, `python3 -m http.server --directory hgvs 8000` will do. Send people the address. The page has the lines that install, try, update and remove each part, and the commit that everything was built from.

For a new build, make a new folder and put it in the place of the old one. People run the same lines again.

## Without https

An `http://` address works too. The lines on the page then say so to `install.sh` and `pip`, as `--allow-insecure-http` and `--trusted-host`. The checksums come the same way as the files, so they find a broken download but not somebody on the network who changes both. Use `https://` wherever you don't trust everybody on the network.
