# The values a configuration's own files give to plain options (switches, numbers, text, lists of
# those), as JSON. Options set only by NixOS itself are left out: forcing them can abort the whole
# evaluation in ways builtins.tryEval cannot catch, so the panel passes those it has seen abort in
# `skip` and asks again.
{
  configuration,
  host,
  skip ? "[]",
}:
let
  isFlake = builtins.pathExists (configuration + "/flake.nix");
  flake = builtins.getFlake configuration;
  system =
    if isFlake then
      flake.nixosConfigurations.${host}
    else
      import <nixpkgs/nixos> { configuration = /. + configuration + "/configuration.nix"; };
  root = if isFlake then flake.outPath else configuration;
  inherit (system.pkgs) lib;

  skipped = builtins.fromJSON skip;
  scalarTypes = [
    "bool"
    "int"
    "float"
    "str"
    "enum"
    "path"
    "nonEmptyStr"
    "singleLineStr"
    "separatedString"
    "positiveInt"
    "unsignedInt"
    "unsignedInt8"
    "unsignedInt16"
    "unsignedInt32"
    "intBetween"
    "numberBetween"
    "numberPositive"
    "ipAddress"
  ];
  containerTypes = [
    "nullOr"
    "listOf"
    "unique"
  ];
  isPlainType =
    type:
    builtins.elem type.name scalarTypes
    || lib.hasPrefix "strMatching" type.name
    || builtins.elem type.name containerTypes && isPlainType type.nestedTypes.elemType;

  isOwnFile = file: lib.hasPrefix "${root}/" (toString file);
  ownFiles = option: builtins.filter isOwnFile option.files;

  # Asking an option for its files forces its default, and the defaults of options for services
  # that are not enabled often abort. Only options whose every name part occurs as a word in the
  # configuration's own files are asked, which leaves almost all of those out.
  ownWords =
    let
      nixFiles = builtins.filter (lib.hasSuffix ".nix") (lib.filesystem.listFilesRecursive root);
      words = file: builtins.filter builtins.isString (builtins.split "[^A-Za-z0-9_'-]+" (builtins.readFile file));
    in
    builtins.listToAttrs (
      map (word: {
        name = word;
        value = true;
      }) (lib.concatMap words nixFiles)
    );
  isMentioned = option: builtins.all (part: ownWords ? ${part}) option.loc;
  # The panel finds the option to skip by this context line, because the abort itself often
  # names another option that this one's definitions depend on.
  isShown =
    option:
    let
      name = lib.showOption option.loc;
    in
    !(option.internal or false)
    && option.visible or true == true
    && isPlainType option.type
    && !builtins.elem name skipped
    && isMentioned option
    && builtins.addErrorContext "while reading option ${name} for the panel" (ownFiles option != [ ]);

  # Paths are written as text: builtins.toJSON would copy them into the store.
  plain =
    value:
    if builtins.isPath value then
      toString value
    else if builtins.isList value then
      map plain value
    else
      value;
  read =
    option:
    let
      value = plain option.value;
      result = builtins.addErrorContext "while reading option ${lib.showOption option.loc} for the panel" (
        builtins.tryEval (builtins.deepSeq value value)
      );
    in
    {
      inherit (option) loc;
      value = if result.success then result.value else null;
      failed = !result.success;
      files = map (file: lib.removePrefix "${root}/" (toString file)) (ownFiles option);
    };
in
map read (builtins.filter isShown (lib.collect lib.isOption system.options))
