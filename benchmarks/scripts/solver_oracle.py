
"""Independently enumerate integer and boolean finite domains behind the CLI."""
import argparse
from datetime import datetime, timezone
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import tempfile


def atom(value):
    return {"type":"boolean" if isinstance(value,bool) else "integer","value":value}


def known(value):
    return {"state":"known","value":atom(value)}


def key(name):
    return {"scope":"project","owner":"oracle","name":name}


def ref(name):
    return {"kind":"key","key":key(name)}


def literal(value):
    return {"kind":"literal","value":atom(value)}


def compare(operation,left,right):
    return {"op":"compare","operation":operation,"left":left,"right":right}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    args=parser.parse_args()
    cli=args.binary.resolve(strict=True)
    rows=[]
    with tempfile.TemporaryDirectory(prefix="cw-oracle-") as directory:
        directory=Path(directory)
        domain_path=directory/"domain.json"
        rules_path=directory/"rules.json"
        variables=[("LIMIT",[-2,-1,0,1,2],3),("FEATURE",[False,True],1),("UNRELATED",[False,True],5)]
        for minimum, maximum, start_limit, start_feature in itertools.product((-3,-1,0,1),(-3,0,2),(-2,2),(False,True)):
            baseline={"LIMIT":start_limit,"FEATURE":start_feature,"UNRELATED":False}
            domain={"schema_version":"configwitness-domain/1","variables":[
                {"key":key(name),"weight":weight,"values":list(map(known,values))}
                for name,values,weight in variables
            ],"baseline":[{"key":key(name),"value":known(value)} for name,value in baseline.items()],
            "assumptions":[compare("less_equal",ref("LIMIT"),literal(maximum))]}
            rule={"schema_version":"configwitness-rules/1","rules":[{"id":"threshold","code":"CW006","severity":"error",
                "when":{"op":"truthy","value":ref("FEATURE")},
                "requires":compare("greater_equal",ref("LIMIT"),literal(minimum))}]}
            domain_path.write_text(json.dumps(domain),encoding="ascii")
            rules_path.write_text(json.dumps(rule),encoding="ascii")
            feasible=[(limit,feature,aux) for limit,feature,aux in itertools.product(
                variables[0][1],variables[1][1],variables[2][1]) if limit<=maximum]
            violations=[(limit,feature,aux) for limit,feature,aux in feasible if feature and limit<minimum]
            costs=[3*(limit!=start_limit)+int(feature!=start_feature)+5*int(aux) for limit,feature,aux in violations]
            expected="sat" if violations else ("unsat" if feasible else "unknown")
            for strategy in ("full","sliced"):
                command=[cli,"counterexamples","--rules",rules_path,"--domain",domain_path,"--strategy",strategy]
                query=json.loads(subprocess.check_output(command,timeout=15))["queries"][0]
                actual=query["status"]
                assert actual==expected,(minimum,maximum,baseline,strategy,query)
                if violations:
                    witness=query["witnesses"][0]
                    assert query["optimal"] and witness["cost"]==min(costs),query
                    assigned={item["key"]["name"]:item["value"]["value"]["value"] for item in witness["assignment"]}
                    assert (assigned["LIMIT"],assigned["FEATURE"],assigned["UNRELATED"]) in violations,query
                elif not feasible:
                    assert query["reason"]=="infeasible_assumptions",query
                rows.append({"minimum":minimum,"maximum":maximum,"baseline":baseline,"strategy":strategy,
                             "expected":expected,"actual":actual,"nodes":query["visited_nodes"],
                             "cost":query["witnesses"][0]["cost"] if query["witnesses"] else None})
    report={"schema_version":"configwitness-solver-oracle/1",
            "timestamp_utc":datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "binary_sha256":hashlib.sha256(cli.read_bytes()).hexdigest(),
            "cases":len(rows),"oracle":"independent Python Cartesian enumeration",
            "actual":{key:sum(row["actual"]==key for row in rows) for key in ("sat","unsat","unknown")},
            "matched":len(rows),"raw":rows}
    with args.out.open("x",encoding="utf-8") as output:
        json.dump(report,output,indent=2)
        output.write("\n")
    print(json.dumps({key:value for key,value in report.items() if key!="raw"},indent=2))


if __name__=="__main__":
    main()
