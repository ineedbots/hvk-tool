"""Generate reproducible, valid Lua compiler stress inputs; does not run Lua."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import sys


def expression(rng, depth=3):
    if depth <= 0:
        return rng.choice(["a", "b", "c", "0", "1", "-1", "0.5", "16777217", "1e-30"])
    choice = rng.randrange(5)
    if choice == 0:
        return "(- " + expression(rng, depth-1) + ")"
    if choice == 1:
        return "math.abs(" + expression(rng, depth-1) + ")"
    left, right = expression(rng, depth-1), expression(rng, depth-1)
    return "(" + left + " " + rng.choice(["+", "-", "*", "/", "%", "^"]) + " " + right + ")"


def condition(rng, depth=2):
    if depth == 0:
        return rng.choice(["a < b", "b <= c", "a == c", "a ~= b", "b > c", "c >= a", "flag", "not other"])
    return "(" + condition(rng, depth-1) + rng.choice([" and ", " or "]) + condition(rng, depth-1) + ")"


def fixed_cases():
    for operator in ["+", "-", "*", "/", "%", "^", "..", "==", "~=", "<", "<=", ">", ">=", "and", "or"]:
        value = '"a"' if operator == ".." else "1.25"
        yield "operator-" + str(["+", "-", "*", "/", "%", "^", "..", "==", "~=", "<", "<=", ">", ">=", "and", "or"].index(operator)), f"local a,b=...; return a {operator} b, {value} {operator} {value}\n"
    yield "lexical", """-- single line
--[==[ long comment ]==]
local a=[=[\nlong\nstring]=]
local b="\\000\\001\\127\\128\\255\\n\\r\\t\\v\\b\\f\\\\\\\""
local c='\\\'single'
return a,b,c,0xff,1.25e-7,.5,5.
"""
    yield "byte-strings", "return \"" + "".join(f"\\{i:03d}" for i in range(256)) + '\"\n'
    # Target lexer/folder blocks absent from the golden baseline in IDA.
    yield "utf8-bom", "\ufefflocal a=...; return a\n"
    yield "line-endings", "--[=[ unmatched ]==] inside comment ]=]\r\nlocal a=[==[\r\nx\rtext\n\ry]==]\r\nreturn a\r"
    yield "fold-nan", "return (-1)^0.5,0^(-1),(-0)^(-3),1e50-1e50,1e50/1e50\n"
    yield "literal-boundaries", "return 0,-0,16777215,16777216,16777217,3.402823466e38,1.17549435e-38,1.40129846e-45,1e-50,1e50,0/0,1/0,-1/0\n"
    yield "parallel-assignment", "local t,i={},1; t[i],i=i,i+1; local a,b,c=...; a,b,c=b,c,a; t,a=a,t; return t,a,b,c\n"
    yield "multret", "local function f(...) return ... end; local a,b,c=f(f(...)); local t={f(a,b,c)}; return f(t,f(...))\n"
    yield "closures", "local a=...; local function f(b) return function(c) a=a+b+c; return function(...) return a,b,c,... end end end; return f\n"
    yield "recursive-shadow", "local x=1; local function f(n) if n<=0 then return x end; local x=n; return f(n-1)+x end; return f\n"
    yield "method", "local t={}; function t.a:b(x,...) return self,x,... end; return t.a:b(1,...)\n"
    yield "scope-close", "local fs={}; for i=1,10 do local x=i; fs[i]=function() return x end; if i==5 then break end end; do local x=...; fs.extra=function() return x end end; return fs\n"
    yield "generic-for", "local out={}; for k,v in pairs(...) do if k then out[k]=v elseif v then break end end; return out\n"
    yield "repeat-scope", "local a,b=...; repeat local x=f(a); a=x until (x and b) or a==nil; return a\n"
    yield "boolean-value", "local a,b,c,d=...; a=(a and b) or (c and d); b=(a or c) and (b or d); return a,b\n"
    yield "concat", "local a,b,c,d=...; return a..b..c..d, (a..b)..(c..d),#a,not b,-c\n"
    yield "table-mixed", "local a=...; return {a, [a]=a, name={a,a}, [1]=false, a, f(a), f()}\n"
    for count in [49, 50, 51, 100, 255, 256, 257, 511, 512, 513, 1024]:
        yield f"table-list-{count}", "return {" + ",".join(str(i) for i in range(count)) + "}\n"
    for count in [255, 256, 257, 512]:
        yield f"table-keys-{count}", "local t={};\n" + "\n".join(f't["key{i}"]="value{i}"' for i in range(count)) + "\nreturn t\n"
    for count in [32, 64, 128, 180]:
        names = ",".join(f"x{i}" for i in range(count))
        # Returning every local needs another count registers for return values.
        # Keep high-local-count cases below the configured register ceiling.
        returns = names if count <= 64 else f"x0,x{count-1}"
        yield f"registers-{count}", f"local {names}=...; return {returns}\n"
    yield "long-string", 'return "' + "x" * 16384 + '"\n'
    yield "long-jump", "local a,b=...; if a then\n" + "a=a+b\n" * 1500 + "end; return a\n"


def generated_case(rng, index):
    prefix = "local a,b,c,flag,other=...;\n"
    cond = condition(rng)
    value = expression(rng)
    variant = index % 8
    if variant == 0:
        body = f"return {value}\n"
    elif variant == 1:
        body = f"if {cond} then a={value} elseif {condition(rng)} then b=a else c=b end; return a,b,c\n"
    elif variant == 2:
        body = f"while {cond} do a={value}; if {condition(rng, 1)} then break end; b=b+1 end; return a,b\n"
    elif variant == 3:
        body = f"repeat a={value}; b=b+1 until {cond}; return a,b\n"
    elif variant == 4:
        body = f"for i=1,10,2 do local x={value}; if {cond} then a=x else b=i end end; return a,b\n"
    elif variant == 5:
        body = f"local function f(x,...) local y={value}; return function(z) if {cond} then return x,y,z else return a,b,c end end,... end; return f\n"
    elif variant == 6:
        body = f"local t={{a,b,[c]={value},field={value}}}; t[a],a=a,t[b]; return t,a\n"
    else:
        body = f"a=({cond}) and ({value}) or b; return a, f(a,b), f({value},...)\n"
    return prefix + body


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--seed", type=int, default=0x54365043)
    parser.add_argument("--count", type=int, default=256, help="random cases in addition to fixed boundary cases")
    args = parser.parse_args()
    if args.count < 0:
        parser.error("count must be nonnegative")
    args.output.mkdir(parents=True, exist_ok=False)
    cases = []
    sources = list(fixed_cases())
    for index in range(args.count):
        sources.append((f"random-{index:04d}", generated_case(random.Random(args.seed + index), index)))
    for index, (feature, source) in enumerate(sources):
        name = f"{index:04d}-{feature}.lua"
        raw = source.encode("utf-8")
        (args.output / name).write_bytes(raw)
        cases.append(dict(file=name, feature=feature, logical="test.lua", sha256=hashlib.sha256(raw).hexdigest()))
    document = dict(schema=1, generator_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                    python=sys.version, seed=args.seed, random_cases=args.count, cases=cases)
    (args.output / "manifest.json").write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    print(f"Generated {len(cases)} inputs: {args.output / 'manifest.json'}")


if __name__ == "__main__":
    main()
