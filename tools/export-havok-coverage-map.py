"""Export symbol/CFG metadata from the already-open IDA database (no IDB edits)."""
import argparse
import json
from pathlib import Path
import urllib.request


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--endpoint", default="http://127.0.0.1:13337/mcp")
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists():
        parser.error("output must be new")
    output.parent.mkdir(parents=True, exist_ok=True)
    # Run inside IDA: only query APIs and write the requested metadata export.
    script = '''import hashlib, json, pathlib
import ida_bytes, ida_funcs, ida_gdl, ida_idaapi, ida_name, ida_nalt, idautils
base = ida_nalt.get_imagebase()
rows = []
for ea in idautils.Functions():
    function = ida_funcs.get_func(ea)
    name = ida_name.get_name(ea)
    blocks = []
    for block in ida_gdl.FlowChart(function):
        if block.start_ea == block.end_ea:
            continue
        instructions = [[address-base, ida_bytes.get_item_size(address)]
                        for address in idautils.Heads(block.start_ea, block.end_ea)
                        if ida_bytes.is_code(ida_bytes.get_full_flags(address))]
        blocks.append(dict(start=block.start_ea-base, end=block.end_ea-base,
                           successors=[b.start_ea-base for b in block.succs()],
                           instructions=instructions))
    rows.append(dict(start=ea-base, name=name, blocks=blocks))
input_path = pathlib.Path(ida_nalt.get_input_file_path())
document = dict(schema=1, image_base=base, input_path=str(input_path),
                dll_sha256=hashlib.sha256(input_path.read_bytes()).hexdigest(),
                functions=rows)
with open(OUTPUT, 'x', encoding='utf-8', newline='\\n') as stream:
    json.dump(document, stream, separators=(',', ':'))
print(json.dumps(dict(functions=len(rows), blocks=sum(len(f['blocks']) for f in rows))))
'''.replace("OUTPUT", repr(str(output)))
    request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "py_eval", "arguments": {"code": "exec(" + repr(script) + ")"}}}
    with urllib.request.urlopen(urllib.request.Request(
        args.endpoint, json.dumps(request).encode(), {"Content-Type": "application/json"}
    ), timeout=120) as response:
        result = json.load(response)
    if "error" in result:
        raise RuntimeError(result["error"])
    for block in result.get("result", {}).get("content", []):
        if block.get("type") == "text":
            print(block["text"])
    if not output.is_file():
        raise RuntimeError("IDA did not produce the coverage map")
    print(output)


if __name__ == "__main__":
    main()
