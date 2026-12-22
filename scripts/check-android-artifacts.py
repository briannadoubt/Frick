"""Inspect a local Maven publication before consuming its release variants."""
from io import BytesIO
import json
from pathlib import Path
import sys
from zipfile import ZipFile

module, = Path(sys.argv[1]).glob("dev/frick/frick-client/*/*.module")
metadata = json.loads(module.read_text())
version = metadata["component"]["version"]
variants = [v for v in metadata["variants"] if v["attributes"]["org.gradle.category"] == "library"]
assert len(variants) == 4
for variant in variants:
    ui = bool(variant.get("capabilities"))
    if ui:
        assert variant["capabilities"] == [{"group": "dev.frick", "name": "frick-client-ui", "version": version}]
    deps = variant["dependencies"]
    assert any(d["group"].startswith("androidx.compose") for d in deps) == ui
    assert not any(d["group"] == "dev.frick" for d in deps)
    artifact, = variant["files"]
    path = module.parent / artifact["name"]
    with ZipFile(path) as aar, ZipFile(BytesIO(aar.read("classes.jar"))) as classes:
        names = classes.namelist()
        assert len(names) == len(set(names))
        assert "dev/frick/client/FrickClient.class" in names
        for package in ["dev/frick/client/compose/", "dev/frick/design/"]:
            assert any(n.startswith(package) for n in names) == ui
    print(variant["name"], path.name, path.stat().st_size, "bytes", len(deps), "direct dependencies")
