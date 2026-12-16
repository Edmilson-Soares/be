#!/usr/bin/env python3
"""Generates synthetic programs to measure the cost of SCCP.
  wide K   : K sequential diamonds inside a loop (many blocks, simple constants)
  rotate K : K variables rotated in a loop, initialized with different values (worst case:
             the `Over` value propagates against the RPO order, one variable per round)
  ripple K : like rotate, but all the variables are 1 except the last, which comes from a
             parameter: the `Over` value moves one variable per round (real worst case: K rounds)
  chain K  : chain of K constants that depend on each other inside a loop"""
import sys

def wide(k):
    body = []
    for i in range(k):
        body.append(f"        if c{i % 4} == {i % 4} {{ x = x + {i} }} else {{ x = x - {i} }}")
    return ("fn run(n: int): int {\n    let c0 = 0\n    let c1 = 1\n    let c2 = 2\n    let c3 = 3\n    let x = 0\n    let i = 0\n"
            "    while i < n {\n" + "\n".join(body) + "\n        i = i + 1\n    }\n    return x\n}\n")

def rotate(k):
    decl = "\n".join(f"    let v{i} = {i}" for i in range(k))
    rot = "        let t = v0\n" + "\n".join(f"        v{i} = v{i + 1}" for i in range(k - 1)) + f"\n        v{k - 1} = t"
    ret = " + ".join(f"v{i}" for i in range(0, k, max(1, k // 8)))
    return (f"fn run(n: int): int {{\n{decl}\n    let i = 0\n    while i < n {{\n{rot}\n        i = i + 1\n    }}\n    return {ret}\n}}\n")

def ripple(k):
    decl = "\n".join(f"    let v{i} = 1" for i in range(k - 1)) + f"\n    let v{k - 1} = n"
    rot = "        let t = v0\n" + "\n".join(f"        v{i} = v{i + 1}" for i in range(k - 1)) + f"\n        v{k - 1} = t"
    ret = " + ".join(f"v{i}" for i in range(0, k, max(1, k // 8)))
    return (f"fn run(n: int): int {{\n{decl}\n    let i = 0\n    while i < n {{\n{rot}\n        i = i + 1\n    }}\n    return {ret}\n}}\n")

def chain(k):
    decl = "    let a0 = 1\n" + "\n".join(f"    let a{i} = 0" for i in range(1, k))
    body = "\n".join(f"        a{i} = a{i - 1} + 1 - 1" for i in range(1, k))
    return (f"fn run(n: int): int {{\n{decl}\n    let i = 0\n    while i < n {{\n{body}\n        a0 = a{k - 1}\n        i = i + 1\n    }}\n    return a{k - 1}\n}}\n")

if __name__ == "__main__":
    kind, k = sys.argv[1], int(sys.argv[2])
    print({"wide": wide, "rotate": rotate, "ripple": ripple, "chain": chain}[kind](k) + "fn main() { print(run(3)) }")
