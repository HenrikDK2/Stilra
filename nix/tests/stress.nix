{ pkgs, seed }:
let
  storePaths = builtins.filter (path: path != "")
    (pkgs.lib.splitString "\n" (builtins.readFile "${seed}/store-paths"));
  scripts = pkgs.runCommand "stilra-stress-test-scripts" { } ''
    mkdir -p "$out"
    cp ${./stress.py} "$out/stress.py"
    cp ${./stress_command.py} "$out/stress_command.py"
    cp ${./stress_memory.py} "$out/stress_memory.py"
    cp ${./stress_timing.py} "$out/stress_timing.py"
    cp ${./stress_worktree.py} "$out/stress_worktree.py"
  '';
in pkgs.testers.nixosTest {
  name = "stilra-stress";
  nodes.machine = { lib, ... }: {
    nix.enable = true;
    nix.settings = {
      experimental-features = [ "nix-command" "flakes" ];
      substituters = lib.mkForce [ ];
      flake-registry = "";
    };
    environment.systemPackages = [ pkgs.git pkgs.python3 ];
    users.users.stress = { isNormalUser = true; uid = 1000; };
    documentation.man.enable = false;
    virtualisation = {
      # The allocator still reserves its first two cores. These are guest cores;
      # this smoke test verifies execution, not comparable performance timings.
      cores = 4;
      memorySize = 5120;
      diskSize = 24576;
      additionalPaths = [ seed ] ++ map builtins.storePath storePaths;
      writableStore = true;
      writableStoreUseTmpfs = false;
      vlans = [ ];
      qemu.forceAccel = lib.mkForce true;
      qemu.networkingOptions = lib.mkForce [ "-nic none" ];
    };
  };
  testScript = ''
    import os
    import tarfile
    from datetime import timedelta
    from pathlib import Path

    assert os.access("/dev/kvm", os.R_OK | os.W_OK), "stress smoke requires KVM"
    machine.start()
    machine.wait_for_unit("multi-user.target")
    machine.succeed("install -d -o stress -g users -m 0700 /run/user/1000")
    machine.succeed("cp -r --no-preserve=mode,ownership ${seed}/cargo /home/stress/.cargo")
    machine.succeed("chown -R stress:users /home/stress/.cargo")
    try:
        output = machine.succeed(
            "runuser -u stress -- env XDG_RUNTIME_DIR=/run/user/1000 "
            "python3 ${scripts}/stress.py ${seed}", timeout=timedelta(minutes=90)
        )
        print(output)
    finally:
        # Diagnostic export must not hide the original workload failure.
        try:
            status, output = machine.execute(
                "if [ -d /home/stress/repository/.target/stress ]; then "
                "cp -r /home/stress/repository/.target/stress /tmp/shared/ && "
                "if [ -d /home/stress/repository/.target/logs ]; then "
                "cp -r /home/stress/repository/.target/logs /tmp/shared/stress/runner-logs; fi; fi"
            )
            if status:
                print(f"stress-vm: evidence export failed ({status}): {output}")
            elif destination := os.environ.get("STILRA_STRESS_EVIDENCE"):
                evidence = machine.shared_dir / "stress"
                if evidence.is_dir():
                    temporary = Path(destination + ".tmp")
                    with tarfile.open(temporary, "w:gz", dereference=False) as archive:
                        archive.add(evidence, arcname="stress")
                    temporary.replace(destination)
        except Exception as error:
            print(f"stress-vm: evidence export unavailable: {error}")
  '';
}
