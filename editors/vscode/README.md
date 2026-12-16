# BÊ for Visual Studio Code

Support for `.bex` files:

- highlighting, also in the code blocks of Markdown (` ```be `);
- errors while typing, from `be check`;
- **Run** above `fn main`, in the title of the editor and in the command palette; **Run Test** above each test of a `*.test.bex` file; also *Run All Tests*, *Build Executable*, *New Project*, *Add Package* and *Install Packages*;
- outline, go to definition (in the file and in the modules it imports by path), completion, descriptions and snippets.

It needs `be`: from the `PATH`, from `~/.be/bin/be`, or from the setting `be.path`. `be.check` chooses when to look for errors: `type`, `save` or `off`. The compiler stops at the first error, so each file shows one at a time.

## Build and install

```sh
npm ci
npm run package
code --install-extension be-lang.vsix
```

Go to definition and completion read the text of the files, without types: `x.name` may suggest the members of another struct.
