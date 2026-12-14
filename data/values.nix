# The values a configuration's own files give to plain options (switches, numbers, text, lists of
# those), and whether it imports the panel's module, as JSON. Options set only by NixOS itself are left out: forcing them can abort the whole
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
  shownFile =
    file: if isOwnFile file then lib.removePrefix "${root}/" (toString file) else toString file;

  # Asking an option for its files forces its default, and the defaults of options for services
  # that are not enabled often abort. Only options whose every name part occurs as a word in the
  # configuration's own files are asked, which leaves almost all of those out.
  ownWords =
    let
      # The panel's own values are JSON, read by a module beside them.
      isRead =
        file:
        lib.hasSuffix ".nix" file
        || lib.hasInfix "/nixos-configuration-panel/" file && lib.hasSuffix ".json" file;
      nixFiles = builtins.filter isRead (map toString (lib.filesystem.listFilesRecursive root));
      words = file: wordsOf (builtins.readFile file);
    in
    builtins.listToAttrs (
      map (word: {
        name = word;
        value = true;
      }) (lib.concatMap words nixFiles)
    );
  wordsOf =
    text:
    builtins.filter (word: builtins.isString word && word != "") (
      builtins.split "[^A-Za-z0-9_'-]+" text
    );
  # A name such as environment.etc."foo.conf" is written as several words.
  isMentioned =
    option: builtins.all (part: builtins.all (word: ownWords ? ${word}) (wordsOf part)) option.loc;
  # The panel finds the option to skip by this context line, because the abort itself often
  # names another option that this one's definitions depend on.
  isSetByOwnFiles =
    option:
    let
      name = lib.showOption option.loc;
    in
    !(option.internal or false)
    && option.visible or true == true
    && !builtins.elem name skipped
    && isMentioned option
    && builtins.addErrorContext "while reading option ${name} for the panel" (ownFiles option != [ ]);
  isShown = option: isPlainType option.type && isSetByOwnFiles option;

  # The options inside a submodule (services.openssh.settings.PermitRootLogin) are evaluated
  # with it, and are found in its evaluation.
  isOpened =
    option:
    option.type.name == "submodule" && option ? valueMeta.configuration && isSetByOwnFiles option;
  # Each named entry of an attribute set of submodules (users.users.<name>) is a submodule of its own.
  hasNamedEntries =
    option:
    builtins.elem option.type.name [
      "attrsOf"
      "lazyAttrsOf"
    ]
    && option.type.nestedTypes.elemType.name or "" == "submodule"
    && option ? valueMeta.attrs
    && isSetByOwnFiles option;
  optionsOf = configuration: lib.collect lib.isOption configuration.options;
  withSubOptions =
    option:
    if isOpened option then
      lib.concatMap withSubOptions (optionsOf option.valueMeta.configuration)
    else if hasNamedEntries option then
      lib.concatMap (entry: lib.concatMap withSubOptions (optionsOf entry.configuration)) (
        builtins.attrValues option.valueMeta.attrs
      )
    else
      [ option ];

  # Paths are written as text: builtins.toJSON would copy them into the store.
  plain =
    value:
    if builtins.isPath value then
      toString value
    else if builtins.isList value then
      map plain value
    else
      value;
  # A list's definitions each keep their file, so the panel can show which entry comes from where.
  # Only those at the winning priority are kept by the module system.
  definitions =
    option:
    if builtins.elem option.type.name [
      "listOf"
      "unique"
    ] then
      map (definition: {
        file = shownFile definition.file;
        value = plain definition.value;
      }) option.definitionsWithLocations
    else
      [ ];
  read =
    option:
    let
      found = {
        value = plain option.value;
        definitions = definitions option;
      };
      result = builtins.addErrorContext "while reading option ${lib.showOption option.loc} for the panel" (
        builtins.tryEval (builtins.deepSeq found found)
      );
    in
    {
      inherit (option) loc;
      priority = option.highestPrio;
      value = if result.success then result.value.value else null;
      definitions = if result.success then result.value.definitions else [ ];
      failed = !result.success;
      files = map (file: lib.removePrefix "${root}/" (toString file)) (ownFiles option);
    };
in
{
  # Declared by the module the panel writes beside its values.
  isImported = system.options ? nixos-configuration-panel;
  values = map read (
    builtins.filter isShown (lib.concatMap withSubOptions (lib.collect lib.isOption system.options))
  );
}
