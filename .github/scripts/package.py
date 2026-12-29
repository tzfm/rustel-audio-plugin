import sys
from copy import copy
from pathlib import Path
from stat import FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY
from zipfile import ZIP_DEFLATED, ZipFile


def copy_entry(source, output, entry, name):
    target = copy(entry)
    target.filename = name
    if not target.external_attr:
        target.external_attr = FILE_ATTRIBUTE_DIRECTORY if entry.is_dir() else FILE_ATTRIBUTE_ARCHIVE
    output.writestr(target, source.read(entry))


def package(source, destination, platform, live=None):
    name = f"Rustel-{platform}.zip"
    folders = {"Rustel.vst3": "VST3", "Rustel.clap": "CLAP"}
    with ZipFile(source / name) as plugins, ZipFile(destination / name, "x", ZIP_DEFLATED) as output:
        notices = plugins.read("LICENSE.txt")
        for entry in plugins.infolist():
            if entry.filename == "LICENSE.txt":
                continue
            root = entry.filename.split("/", 1)[0]
            copy_entry(plugins, output, entry, f"{folders[root]}/{entry.filename}")
        if live:
            with ZipFile(source / f"rustel-Live-{live}.zip") as project:
                prefix = "rustel Live Project/"
                combined = project.read(prefix + "LICENSE.txt")
                if not b" ".join(combined.split()).startswith(b" ".join(notices.split())):
                    raise ValueError(f"Missing plugin notices for {platform}")
                notices = combined
                for entry in project.infolist():
                    if not entry.filename.startswith(prefix):
                        raise ValueError(entry.filename)
                    path = entry.filename.removeprefix(prefix)
                    if path and path != "LICENSE.txt":
                        copy_entry(project, output, entry, f"Max for Live/{path}")
        output.writestr("LICENSE.txt", notices)


source, destination = map(Path, sys.argv[1:])
destination.mkdir(parents=True, exist_ok=True)
package(source, destination, "windows-x64", "windows-x64")
package(source, destination, "macos-universal", "arm64")
package(source, destination, "linux-x64")
