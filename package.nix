{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gtk4,
  libadwaita,
  adwaita-icon-theme,
}:

rustPlatform.buildRustPackage {
  pname = "nixos-configuration-panel";
  version = (lib.importTOML ./Cargo.toml).package.version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./src
      ./data
    ];
  };

  cargoLock.lockFile = ./Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
  ];

  buildInputs = [
    gtk4
    libadwaita
  ];

  # The sidebar's icons: libadwaita bundles only a few, and not every desktop
  # installs an icon theme. Added last, so the desktop's own theme wins.
  preFixup = ''
    gappsWrapperArgs+=(--suffix XDG_DATA_DIRS : "${adwaita-icon-theme}/share")
  '';

  postInstall = ''
    install -Dm444 -t $out/share/applications data/*.desktop
    install -Dm555 data/activate.sh $out/lib/nixos-configuration-panel/activate
    policy=$out/share/polkit-1/actions/io.github.schotjechrisman.NixosConfigurationPanel.activate.policy
    install -Dm444 data/activate.policy $policy
    substituteInPlace $policy --replace-fail @helper@ $out/lib/nixos-configuration-panel/activate
  '';

  meta = {
    description = "Settings window for NixOS options";
    homepage = "https://github.com/SchotjeChrisman/nixos-configuration-panel";
    license = lib.licenses.mit;
    mainProgram = "nixos-configuration-panel";
    platforms = lib.platforms.linux;
  };
}
