# Where the numbers come from

The documents of this repository give numbers from replays of settled records. This page names the data behind each one
and says whether you can run it again.

Three things hold for all of them. The settled values are the ones each source lists, taken in the order the source
dates them; nobody was shown a suggestion and confirmed it. "Right" means equal to the value the source lists. And most
were measured once, on the version of the library current then, not again at every release.

## What you can run again

| Measurement | Data | Scripts |
|---|---|---|
| The table that opens the README, and the comparison with other methods | NCBI BioSample, human samples | [`benchmarks/biosample`](../benchmarks/biosample/README.md) in this repository, with the ids of the records used |
| A memory carried across a revision, and the watch that notices it within 54 and 163 records | Chicago food inspections; OSHA severe injury reports | [revision-claim](https://github.com/iyulab/gil-replication/tree/main/revision-claim) in the replication kit, reported in [a note](https://doi.org/10.5281/zenodo.25259052) |
| Abstained values corrected more often later (3.51 and 1.70 times) | NVD; Mozilla Bugzilla | [abstention-claim](https://github.com/iyulab/gil-replication/tree/main/abstention-claim) in the replication kit; the second only approximately, since bug histories change |

For every other number below the data is named and the scripts are not published. Take it as a report of what was seen,
and measure on your own records before relying on it.

## Choosing what to trust

The sections are those of [choosing.md](choosing.md). The short names are explained under [Data](#data).

| Section | Measurement | Data |
|---|---|---|
| When to choose | 3.51 and 1.70 times | NVD, first weakness type; Bugzilla, first component |
| The fewest answers | 20, 30 or 50 answers, 21 tasks over their first 500 decisions | Device recalls (1 task), Bugzilla (1), patents (1), BioSample animal, plant and invertebrate (6 each) |
| What the promise says | Three small forms, 9.1 and 1.5 points | OSHA, Texas; Korean fire statistics 2024, Gyeonggi; civil petitions, Yongin |
| | 2.4 points below; 80,000 records; 9.6 and 2.7 points; 0.6 points | Bugzilla |
| | A template whose grade changed at the 2,000th record | Synthetic |
| Which target | 0.88 right at 0.8, and the cost of a wrong value | BioSample human |
| Every band, or all together | Seven replays, 1.10–1.80 times | Device recalls, Bugzilla, patents (two periods), BioSample animal, plant and invertebrate |
| | 0.98 and 0.92 right, 1.25 and 1.65 times, at 0.9 | Chicago 2019–2022; device events, first quarter of 2023 |
| | 21 false alarms on thirteen streams | The thirteen streams below |
| | 5 against 1 | Device recalls |
| | A quarter at 0.77, a tenth at 0.90, the classifier's 0.70 | Bugzilla: bugs its component classifier moved out of triage |
| | 8%, 8% and 22% by sender | Device recalls (firm), Bugzilla (reporter), NEISS 2024 (hospital) |
| Which settlements to count | 0.98 to 0.90; less than a point | Device events, first quarter of 2023; Chicago 2019–2022 |
| | 0.3 and 0.8 points, one value in 200 | Chicago; NEISS 2024. How often people keep a wrong answer was assumed, not observed |
| Values the application fills | 0.97 promised, 0.73 right; checks at their weight | Bugzilla. The filling and the checks were simulated |
| | Changed within 30 days, 26% and 7% | Bugzilla: components set by its bot and by people |
| Values that must not be missed | 2 to 1 of 1,425 | Loghub (Linux, Windows, OpenSSH, Mac) with 1,021 synthetic lines; a model graded them |
| Arrival order and batches | 0.85; 0.82 to 0.91; 0.63 to 0.74 | Bugzilla; BioSample invertebrate; BioSample animal and plant |
| | 1.9, 0.1 and 1.7 points | Device events, January 2024 |
| | 1.5 and 0.2 points | Chicago 2023–2024 |
| | Batches of three | Vehicle complaints 2023–2024 |
| | The first record of a batch, 5.0 and 2.6 points | Device events, first quarters of 2023 and 2022; Chicago 2019–2022 and vehicle complaints held |
| When the code lists change | 0.94 and 0.44; 0.87 and 0.01 | Chicago across July 2018; OSHA across January 2024 |
| | An edition that changed no code, 0.63 times | NEISS 2022 to 2023 |
| | The watch: 54 and 163 records; silent on thirteen streams; once on recalls | Chicago, OSHA; the thirteen streams below; device recalls |
| A record that arrives again | Six times as often, 0.67 against 0.91 | BioSample plant, with the copies put in for the test |
| The similar record layer | Seven in ten; 0.66 to 0.72 | BioSample animal |
| | Ten voters, 1.8 times; the floor on stripped records | Bugzilla |
| | Records reworded | Synthetic |
| Key attributes | `DependsOn` and `KeyFields`, 1.02 times | Bugzilla |
| | A repeated attribute, 1.08, 0.39 and 0.55 times | Device events, first quarter of 2022; OSHA |
| | 701 inspections, one area | Chicago, one ZIP code, 2024 |
| | Concentrations 0.2 to 5 | Bugzilla |
| | Planted copies in six streams, 129 attributes | Bugzilla, patents, BioSample human, animal, plant and invertebrate |
| Values another form has settled | 1.8 times, 0.86 | Patents under two classifications |
| Coarse classes | 10% and 85% | Patents |
| | 19 panels, 54% and 90%, 9% | Device recalls, with the openFDA device classification table |
| After an upgrade | Four versions, the same answers | Device recalls |
| While a person types | Thirteen times, 0.86, 9% of characters; twenty candidates | BioSample plant |
| Several values | 37 classes, 0.46 and 0.44 | Patents |
| A judge where a value holds a record back | Five streams, a ceiling of 0.05 | Answered: Chicago 2019–2022, device events of the first quarter of 2023, NEISS 2024. Too unsure to answer: OSHA, vehicle complaints |
| Asking first | 49% of the typing, 60% of the gain | Device recalls |

**The thirteen streams** with no revision come from nine sources: device events of the first quarters of 2022, 2023 and
2024; Chicago 2019–2022 and 2023–2024; vehicle complaints 2021–2022 and 2023–2024; NEISS 2024; the first 50,000 OSHA
reports; ClinVar; drug events; New York 311 requests; and roadside inspections, which got no answers.

## The other pages

| Page | Measurement | Data |
|---|---|---|
| [Using the decision core](usage.md) | A reordered or shortened history, 0.15 to 1.0% of lookups | MASSIVE 1.1, Korean; CLINC150 |
| | Two to three times the memory | Synthetic |
| [The tree judgment path](tree.md) | One to three points at about half the cost | CLINC150, with a hosted model |
| | No difference on service data that is not English; promotion did not pay | Two Korean service sets of AI Hub (civil complaints, call-centre questions) |

## Data

| Short name | Source |
|---|---|
| BioSample | [NCBI BioSample](https://ftp.ncbi.nlm.nih.gov/biosample/), dump of 2026-09-27, the first record of each submission batch, by package: human, model organism or animal, plant, invertebrate |
| Bugzilla | [Mozilla's Bugzilla](https://bugzilla.mozilla.org/), public bugs of nine products created from January 2025 to October 2026, 90,225 bugs; the component |
| Chicago | [City of Chicago, Food Inspections](https://data.cityofchicago.org/d/4ijn-s7e5); the violation number |
| Device events | openFDA, [device adverse events (MAUDE)](https://open.fda.gov/data/downloads/); the device problem |
| Device recalls | openFDA, [device recalls](https://open.fda.gov/data/downloads/), 58,640 records; the product code |
| Drug events | openFDA, [drug adverse events (FAERS)](https://open.fda.gov/data/downloads/), first quarter of 2024 |
| OSHA | [OSHA severe injury reports](https://www.osha.gov/severe-injury-reports), January 2015 to November 2025; the injury codes |
| NEISS | CPSC, [National Electronic Injury Surveillance System](https://www.cpsc.gov/Research--Statistics/NEISS-Injury-Data), large hospitals |
| Vehicle complaints | NHTSA, Office of Defects Investigation, [complaints received 2020–2024](https://static.nhtsa.gov/odi/ffdd/cmpl/COMPLAINTS_RECEIVED_2020-2024.zip); the component |
| NVD | National Vulnerability Database, [CVE change history](https://services.nvd.nist.gov/rest/json/cvehistory/2.0) |
| ClinVar | [NCBI ClinVar](https://ftp.ncbi.nlm.nih.gov/pub/clinvar/tab_delimited/), release of 2026-10-19 |
| New York 311 | [311 service requests](https://data.cityofnewyork.us/d/erm2-nwe9), one community board of Queens, 2024 |
| Roadside inspections | US Department of Transportation, [inspections](https://data.transportation.gov/d/fx4q-ay7w) and [violations](https://data.transportation.gov/d/876r-jsdb) |
| Loghub | [Loghub](https://github.com/logpai/loghub) system logs, the first 1,000 lines of each of four |
| MASSIVE, CLINC150 | [MASSIVE](https://github.com/alexa/massive) (CC BY 4.0, Copyright Amazon.com Inc. or its affiliates); [CLINC150](https://github.com/clinc/oos-eval) (Larson et al., 2019, CC BY 3.0) |
| Korean fire statistics, petitions | Korea's public data portal, [annual fire statistics](https://www.data.go.kr/data/15060386/fileData.do) and [petitions to Yongin](https://www.data.go.kr/data/15133507/fileData.do) |
| Patents, Korean service sets | AI Hub, Korea: patents by [national key technology](https://aihub.or.kr/aihubdata/data/view.do?dataSetSn=71739) and by [science and technology class](https://aihub.or.kr/aihubdata/data/view.do?dataSetSn=71531), [civil complaints](https://aihub.or.kr/aihubdata/data/view.do?dataSetSn=619) and [call-centre questions](https://aihub.or.kr/aihubdata/data/view.do?dataSetSn=98). Given on application, not open to everyone |

The data stays under the terms of its source, and no source endorses these results. Reports to openFDA do not establish
that a product caused an event, and counts of reports are not incidence.
