# SPDX-License-Identifier: MIT
# Load the real adapter with a fake UNO context and office process.
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
from types import ModuleType, SimpleNamespace

mode = os.environ["IBIS_FAKE_WRITER_MODE"]
if mode == "no-reply":
    sys.exit(1)
if mode == "invalid-reply":
    print("invalid fixture response")
    sys.exit(1)
if mode == "unexpected-code":
    print(json.dumps({"error": "constructor"}))
    sys.exit(1)


def module(name, **members):
    parts = name.split(".")
    for index in range(1, len(parts) + 1):
        path = ".".join(parts[:index])
        sys.modules.setdefault(path, ModuleType(path))
    sys.modules[name].__dict__.update(members)


class NoConnect(Exception):
    pass


class Office:
    def __init__(self, args, **kwargs):
        assert Path(args[0]).name == "soffice"
        assert args[1].startswith("-env:UserInstallation=file:")
        assert "--headless" in args
        assert any(arg.startswith("--accept=pipe,name=ibis_") for arg in args)
        self.status = 1 if mode == "start-failed" else None

    def poll(self):
        return self.status

    def wait(self, **kwargs):
        self.status = 0
        return self.status

    def kill(self):
        self.status = -9


class Document:
    RecordChanges = False

    def supportsService(self, name):
        assert name == "com.sun.star.text.TextDocument"
        return mode != "wrong-document"

    def isReadonly(self):
        return mode == "read-only"

    def getText(self):
        return SimpleNamespace(createEnumeration=lambda: SimpleNamespace(hasMoreElements=lambda: False))

    def getDocumentProperties(self):
        info = SimpleNamespace(getProperties=lambda: [])
        props = SimpleNamespace(getPropertySetInfo=lambda: info)
        return SimpleNamespace(getUserDefinedProperties=lambda: props)

    def getFootnotes(self):
        return SimpleNamespace(getCount=lambda: 0)

    getEndnotes = getFootnotes

    def getReferenceMarks(self):
        return SimpleNamespace(getElementNames=lambda: ())

    getTextSections = getReferenceMarks

    def dispose(self):
        pass


def load(url, name, flags, properties):
    values = {prop.Name: prop.Value for prop in properties}
    assert values["Hidden"] and values["MacroExecutionMode"] == 0 and values["UpdateDocMode"] == 0
    if mode == "open-failed":
        return None
    if mode == "unexpected-value":
        print("PRIVATE UNO DIAGNOSTIC /invented/private-draft.odt", file=sys.stderr)
        raise ValueError("PRIVATE UNO DIAGNOSTIC /invented/private-draft.odt")
    return Document()


def resolver(url):
    assert url.startswith("uno:pipe,name=ibis_")
    if mode == "start-failed":
        raise NoConnect()
    desktop = SimpleNamespace(loadComponentFromURL=load, terminate=lambda: True)
    return SimpleNamespace(ServiceManager=SimpleNamespace(createInstanceWithContext=lambda *args: desktop))


module("uno", getComponentContext=lambda: SimpleNamespace(ServiceManager=SimpleNamespace(
    createInstanceWithContext=lambda *args: SimpleNamespace(resolve=resolver))))
module("com.sun.star.beans", PropertyValue=SimpleNamespace)
module("com.sun.star.beans.PropertyAttribute", REMOVABLE=1)
module("com.sun.star.connection", NoConnectException=NoConnect)
module("com.sun.star.document.MacroExecMode", NEVER_EXECUTE=0)
module("com.sun.star.document.UpdateDocMode", NO_UPDATE=0)
module("com.sun.star.text.ControlCharacter", PARAGRAPH_BREAK=0)
subprocess.Popen = Office
runpy.run_path(sys.argv[1], run_name="__main__")
if mode == "closed-uncleanly":
    sys.exit(1)
