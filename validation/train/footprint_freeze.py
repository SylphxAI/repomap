"""Refit the single preregistered treatment after the engineering screen."""
from footprint_fit import argparse, sha256, Path, json, np, fit, load, torch


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for key in ('lattice','root','out'):
        p.add_argument(key,type=Path)
    args = p.parse_args()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    for tag in ('lattice','footprint'):
        ref = json.loads(Path(tag+'/screen.json').read_bytes())['digests']
        root = args.root if tag=='footprint' else args.lattice
        for i in range(23):
            if sha256((root/f'{i}.data').read_bytes()).hexdigest()!=ref[str(i)]:
                raise ValueError(f'{tag} drift')
    model = fit(load(args,range(23)),False)
    with args.out.open('xb') as f:
        np.savez(f,**{k:v.numpy() for k,v in model.state_dict().items()})


if __name__=='__main__':
    main()
