# Round 6.4

## Baseline · 8 December 2026

Rollback tag `round-6.3-release` points to `d94528c`. The site on port 5180 served `index-Cxm4wbXq.js` with footer `v0.6.3`. The deployed API executable matched the local release executable (SHA-256 `709440E16983FF27B250334AACBEA1293C79B5346EBE9026211BFB6BA8A880E2`).

| Baseline suite | Passed | Failed |
| --- | ---: | ---: |
| `cargo test --workspace --locked` | 48 | 0 |
| `cargo test --workspace --locked -- --ignored` on disposable PostgreSQL at 127.0.0.1 port 55563 | 2 | 0 |
| `npm.cmd run test` (28 Vitest files) | 214 | 0 |

The second Rust command ran both database tests omitted by the default harness. Total Rust tests passed was 50.

## OPEN DECISIONS

- PACKAGE_ALLOWS_HANDWRITTEN_GRN defaults to false. KPMPL to confirm whether handwritten GRNs may satisfy the package requirement.
- Manual gate entry fallback while DataMan is down: gate and gate_doc_authority can create visits today. KPMPL to confirm who may use it and whether it should be audited or flagged.
- Should DataMan trucks with unapproved materials or suppliers be flagged, held, or allowed? Currently allowed.
- Admin reviews newly discovered materials and suppliers. Confirm responsibility for future approvals. Ambiguous descriptions, fuels, packaging, machinery and trade names remain available for review.

## G1 · DataMan material approvals

The old seed matched short commodity names. DataMan-confirmed saves already bypassed manual master validation. Added an exact-name seed, an informational wizard note and an Admin review screen. Confirmed saves also register previously unseen names for review.

### DataMan material inventory

Read-only PostgreSQL snapshot on 8 December 2026, grouped by the original material name for sync-created visits arriving in the preceding 180 days. The seed uses the named recovered-fibre and starch grades below. Other descriptions retain their existing review state.

| Material | Visits | Seed decision |
| --- | ---: | --- |
| (blank) | 1597 | No approval |
| WASTE PAPER (M) - POST CONSUMER | 1247 | Raw material |
| STEAM COAL | 326 | No approval |
| SUPER KRAFT -POST CONSUMER | 248 | Raw material |
| WASTE CORE PIPE (M) - POST CONSUMER | 96 | Raw material |
| HARD MIX WASTE PAPER | 67 | Raw material |
| EUROPEAN OCC 80/20 (POST CONSUMER) | 50 | Raw material |
| WASTE PAPER (M) - PRE-CONSUMER | 46 | Raw material |
| ITALY OCC 95/5 - POST CONSUMER | 40 | Raw material |
| DS OCC - POST CONSUMER | 36 | Raw material |
| LIBYA WASTE PAPER OCC | 35 | Raw material |
| WASTE PAPER | 26 | Raw material |
| HOLLAND OCC 80/20 -POST CONSUMER | 20 | Raw material |
| NETHERLANDS OCC 95/5 -POST CONSUMER | 20 | Raw material |
| OCC 98/2 - POST CONSUMER | 20 | Raw material |
| SPAIN OCC 95/5 | 20 | Raw material |
| UK OCC- 80/20 | 20 | Raw material |
| PORTUGAL OCC -98/2 | 13 | Raw material |
| DIESEL | 11 | No approval |
| UK OCC 98/2 - POST CONSUMER | 11 | Raw material |
| Belgium OCC 95/5 | 10 | Raw material |
| DUBAI OCC - POST CONSUMER | 10 | Raw material |
| EUROPEAN 95/5 OCC - POST CONSUMER | 10 | Raw material |
| ITALY OCC-90/10 | 10 | Raw material |
| OCC No. 11 - POST CONSUMER | 10 | Raw material |
| SOUTH AFRICA OCC - POST CONSUMER | 10 | Raw material |
| WALLMART DS OCC - POST CONSUMER | 10 | Raw material |
| FIBRE CORES | 9 | No approval |
| OCC 80/20 - POST CONSUMR | 9 | Raw material |
| SELECT OCC | 9 | Raw material |
| CORE TUBE | 8 | No approval |
| OIL SEAL | 7 | No approval |
| PAPER GOLD | 7 | No approval |
| WOODEN PLUG | 7 | No approval |
| MIAMI-DS CCC | 6 | No approval |
| SHOPRITE OCC-2  POST CONSUMER | 6 | Raw material |
| COLOR RECORD - POST CONSUMER | 5 | Raw material |
| DUPLEX -POST CONSUMER | 5 | Raw material |
| EDGE PROTECTOR | 5 | No approval |
| MAIZE STARCH | 5 | Raw material |
| MAIZE STARCH POWDER | 5 | Raw material |
| PET STRAP GREEN | 4 | No approval |
| WASTE CORE PIPE | 4 | Raw material |
| BEARING | 3 | No approval |
| BOILER PARTS & COMPONENTS | 3 | No approval |
| DRILL MACHINE | 3 | No approval |
| DSOCC PREMIUM - POST CONSUMER | 3 | Raw material |
| HYDROCHLORIC ACID | 3 | No approval |
| MAIZE | 3 | No approval |
| 00038 D/A WITH VALVE | 2 | No approval |
| 00038 D/A WITH VALVE GUARD | 2 | No approval |
| 1*3 FLEX | 2 | No approval |
| 100 W STREET LIGHT | 2 | No approval |
| 23134 KMBW33C3 CHINA | 2 | No approval |
| 7312 B NACHI | 2 | No approval |
| BEARING NACHI 22224 | 2 | No approval |
| BEARINGS 6206 2Z SKF | 2 | No approval |
| COAL | 2 | No approval |
| CUTTING WHEEL 7`` | 2 | No approval |
| DIGITAL CLAMP METER | 2 | No approval |
| DISSOLVED ACETYLENE | 2 | No approval |
| D\A WITH VALVE | 2 | No approval |
| FILTER CLOTH | 2 | No approval |
| GRINDER | 2 | No approval |
| HYDROLIC PRESSURE SWITCH | 2 | No approval |
| JUNCTION BOX IP 55/56 | 2 | No approval |
| KHAL | 2 | No approval |
| M.S.HEX NUT | 2 | No approval |
| MAIZE (CORN) STARCH | 2 | Raw material |
| MAIZE (CORN) STARCH (50 KG) | 2 | Raw material |
| MS BARS | 2 | No approval |
| PM 2 SCREEN ROLL | 2 | No approval |
| PNEUMATIC CYLENDER REPAIRING | 2 | No approval |
| POLY ALUMINIUM CHLORIDE | 2 | No approval |
| PULP & PAPER MACHINERIES | 2 | No approval |
| REPAIRS & MAINTENENCE | 2 | No approval |
| RINGS | 2 | No approval |
| SLAT CONVEYOR PIN | 2 | No approval |
| SODIUM CHLORIDE | 2 | No approval |
| SS HEX BOLT | 2 | No approval |
| STREET LIGHT | 2 | No approval |
| UNIVERSAL JOINT KIT | 2 | No approval |
| WONDER PPC | 2 | No approval |
| 0.75*12 FLEXIBLE CABEL | 1 | No approval |
| 00-582303-002-PO2T-392 | 1 | No approval |
| 00-582303-003-PO1T-322 MALTIFLEX | 1 | No approval |
| 00-582303-003-PO2T-392 | 1 | No approval |
| 00009 OXYGEN | 1 | No approval |
| 00038 DA/ WITH VALVE | 1 | No approval |
| 01100001 AUTO GUIDE LEVER ASSEMBLY | 1 | No approval |
| 01100001 AUTO GUIDE SENSOR 4 | 1 | No approval |
| 1*12 FLEX | 1 | No approval |
| 1.25-2A BIMETAL RELAY 1-800037 | 1 | No approval |
| 1.5*3 CABLE | 1 | No approval |
| 1.5*3 SHILIDED CABEL | 1 | No approval |
| 1.5*6 C2*WY M/S FR-LHS | 1 | No approval |
| 10 SQ.MM CU LUGS PIN | 1 | No approval |
| 100NB AIR INJECTION NOZZLE 84313990 | 1 | No approval |
| 100W LED COB STREET LIGHT | 1 | No approval |
| 10A DP MCB | 1 | No approval |
| 1100X8VENIMPLAIR | 1 | No approval |
| 12 MM GLAND DC | 1 | No approval |
| 12" PVC SOCKET | 1 | No approval |
| 155/80R13 MILAZE X3 TL 79T CEAT | 1 | No approval |
| 16 SQMM ALU LUGS | 1 | No approval |
| 2.5 C2XWY M/S FR-LSH | 1 | No approval |
| 2.5 X 4 C2XWY | 1 | No approval |
| 20` PT6G JUMBO HOUSING 1.5; | 1 | No approval |
| 210 LTR HP ENKLO | 1 | No approval |
| 210LTR HP ENKLO 68 | 1 | No approval |
| 22213EAKE4c3 NSK | 1 | No approval |
| 22218 EXQW33 KC3 NACHI | 1 | No approval |
| 22222EXW33KC3NACHI | 1 | No approval |
| 22311 exw33k nachi | 1 | No approval |
| 22317 FAG | 1 | No approval |
| 22338 EW 33K | 1 | No approval |
| 23240 KMBW33C3 WBJF-VECPL | 1 | No approval |
| 25MM GLAND SC | 1 | No approval |
| 25X5GI STRIP | 1 | No approval |
| 26/20603 PM-2 SCREEN ROLL | 1 | No approval |
| 26/20953 I 2840.0 I 190.0 I 210.0 100.0 I EBONITE | 1 | No approval |
| 26/20954 I 2700.0 I 273.0 I 300.0 I 90.0 I ELAR PR | 1 | No approval |
| 26/21146 I 2855.0 I 175.0 I 195.0 I 100.0 EBONITE | 1 | No approval |
| 26/21149 I 3800.0 I 272.0 I 300.0 I 100.0 I EBONIT | 1 | No approval |
| 26/21209 I 2850.0 I 190.0 I 210.0 I 100.0 I EBONIT | 1 | No approval |
| 26/250 I 3700 I 11211 I 1258 I 95.0 DRILL PRESS | 1 | No approval |
| 26/275 I 3740.0 I 707.0 I 737.0 I 100.0 ROLL ROCK | 1 | No approval |
| 26/29325 I 3015.0 I227.0 I 100.0 I GRINDING | 1 | No approval |
| 26/29345 I 2850.0 I 0.0 I 205.0 I 100.0 GRINDING | 1 | No approval |
| 26/299 I 3740.0 I 669.5 I 710.5 I 25.0 I SIZE COAT | 1 | No approval |
| 26/309 2850PM2 JUMBO PRESS ROOLL | 1 | No approval |
| 26/322 I 3910.0 I 320.0 I 340.0 I 100.0 I JET STON | 1 | No approval |
| 2800X100X1.25MM | 1 | No approval |
| 28297 CASTEBLE WHITE | 1 | No approval |
| 295/90 R20 WINSUPER | 1 | No approval |
| 30 W/40W/50W MULTY LED FLOOD LIGHT | 1 | No approval |
| 30216 NACHI | 1 | No approval |
| 30312 NACHI | 1 | No approval |
| 32-40A 3RV MPCB SIEMENS | 1 | No approval |
| 33KV HAND GLOVES | 1 | No approval |
| 35 AL LUGS | 1 | No approval |
| 35*3.5 A2XFY | 1 | No approval |
| 3P 25KA 125A 415V MCCB | 1 | No approval |
| 4-6.3ABIMETAL RELAY-80991 | 1 | No approval |
| 50 FLEX | 1 | No approval |
| 50A  230VAC 50/60HZ | 1 | No approval |
| 5MPS SWITCHING MODE POWER SUPLY | 1 | No approval |
| 6003 ZZ NACHI | 1 | No approval |
| 6305 | 1 | No approval |
| 6ES7331 | 1 | No approval |
| 70-95A BIMATEL | 1 | No approval |
| 7326BG NSK | 1 | No approval |
| 750.16 LYFMAX X3 D TT 16PR CET | 1 | No approval |
| 8-13A3VS CIRCUIT BREAKER | 1 | No approval |
| 80 W LED COB HIGH BAY LIGHT | 1 | No approval |
| 8;PVC SOCKET | 1 | No approval |
| 921J501LEAHO | 1 | No approval |
| ABB MAKE 10 1440 RPM TAG 288 | 1 | No approval |
| AC DRIVE INVETOR | 1 | No approval |
| ADAPTOR | 1 | No approval |
| ADAPTOR PLATE | 1 | No approval |
| AH 2311 J AND J | 1 | No approval |
| AIR FILTER 530 CFM | 1 | No approval |
| AIR PILOT VALVE FOR POSITIONER | 1 | No approval |
| ALLEN KEY 3/8`` | 1 | No approval |
| ALTIVAR 2.0KW | 1 | No approval |
| ANABOND 666 | 1 | No approval |
| APC 50/20 APP1 IMPELLER | 1 | No approval |
| APC 50/20 APP1 IMPELLER CF8 SS 304 | 1 | No approval |
| APP 200/40 APP4 IMPELLER | 1 | No approval |
| APP 200/40 APP4 IMPELLER CF8 SS304 | 1 | No approval |
| APP 200/40 APP4 WEAR PLATE CF 8 SS 304 | 1 | No approval |
| APP 3/320 LANTERN A.CI | 1 | No approval |
| ASBESTOS GLAND ROPE  6 MM | 1 | No approval |
| ASIAN ROYAL | 1 | No approval |
| AUTO GUIDE CYLINDER | 1 | No approval |
| AVIRA HB 100W765S90 E8012301 | 1 | No approval |
| B/F GOL YELLOW | 1 | No approval |
| BATTERY CHARGER | 1 | No approval |
| BEARING 22213 EW33 | 1 | No approval |
| BEARING 22216 | 1 | No approval |
| BEARING 23134 KMBW33C CHINA | 1 | No approval |
| BEARING 6206 | 1 | No approval |
| BEARING 6317 2Z C3 SKF | 1 | No approval |
| BEARING 7314 B NACHI | 1 | No approval |
| BEARING 7318 B NTN | 1 | No approval |
| BEARING FAG 24128 BEXL | 1 | No approval |
| BEARING NTN 6319/C3 | 1 | No approval |
| BEARING NTN 7310 | 1 | No approval |
| BEARING NTN NU 313 | 1 | No approval |
| BEARING NTN NUP 317 | 1 | No approval |
| BEARING SKF 208 | 1 | No approval |
| BEARING7312 | 1 | No approval |
| BEARINGS 6203 | 1 | No approval |
| BEARINGS 6203 SKS | 1 | No approval |
| BEARINGS 6205 Z C3 SKF | 1 | No approval |
| BEARINGS 6212 C3 SKF | 1 | No approval |
| BEARINGS 6302 2Z SKF | 1 | No approval |
| BEARINGS 6305 C3SKF | 1 | No approval |
| BEARINGS 6309 Z C3 SKF | 1 | No approval |
| BEARINGS 6312 | 1 | No approval |
| BEARINGS 7312 | 1 | No approval |
| BEARINGS NACHI 23038 | 1 | No approval |
| BEARINGS NTN NUP 317 | 1 | No approval |
| BERA CAT TYRE 28*9*15 506 FC | 1 | No approval |
| BLOW DOWN VALVE | 1 | No approval |
| BLOWER IMPELLER | 1 | No approval |
| BOILER PART &COMPONENTS | 1 | No approval |
| BOPP TAPE 40MM X50MTR | 1 | No approval |
| BOSS MAKE GEAR PUMP | 1 | No approval |
| BOSS MAKE GERR | 1 | No approval |
| BOTTEM PRESSURE SCREEN ROTOR | 1 | No approval |
| BOTTOM WIRE ROLL | 1 | No approval |
| BRAIK LINER | 1 | No approval |
| BUCKET ELEVATOR HEAD PULLEY | 1 | No approval |
| BUFFING WHEEL | 1 | No approval |
| C I GLOBE VALVE 1" | 1 | No approval |
| C S T CONNAECTOR | 1 | No approval |
| CALDERYS MAKE WHYTEHEAT K SUPREME | 1 | No approval |
| CARDAN SHAFT ASSEMBLY | 1 | No approval |
| CAUSTIC | 1 | No approval |
| CAUTIC SODA | 1 | No approval |
| CBT 110 ELMEX CONNECTOR | 1 | No approval |
| CENTER LODE PULLY | 1 | No approval |
| CENTRIFUGAL BLOWER AND 1.HP MOTOR | 1 | No approval |
| CERAMIC BOTTOM CONE | 1 | No approval |
| CHAIMPION GLAND PACKING STYLE 1300 16 MM | 1 | No approval |
| CHAMIPION GLAND STY 68 6 MM | 1 | No approval |
| CHAMPION GASKET SHEET | 1 | No approval |
| CHAMPION PTFE GLAND 10MM | 1 | No approval |
| COMPLETES.S SEALDDIAPHRG | 1 | No approval |
| COMPO METALLIC FRICTION SHEET | 1 | No approval |
| COMPUTER CPU | 1 | No approval |
| CON TOR 9A AC3 230V 50H | 1 | No approval |
| CON TOR 9A AC3 230V 50H 80045 | 1 | No approval |
| CON,TOR 9A AC3 230V50 H | 1 | No approval |
| CONTACTOR 22A,AC3,230V,(80253) | 1 | No approval |
| CONTACTOR 63A | 1 | No approval |
| CONTROL PANNAL | 1 | No approval |
| COOLING FAN | 1 | No approval |
| CORE TUBE Thickness-12mm | 1 | No approval |
| CORE TUBE id-76mm | 1 | No approval |
| CORE TUBE-KAYGAON id-76 mm | 1 | No approval |
| CORIPE | 1 | No approval |
| CORPLPE | 1 | No approval |
| CP PLUS MAKE 08 PORT POE | 1 | No approval |
| CUT OF WHEEL 100*1*16 | 1 | No approval |
| CUT OFF WHEEL 180 3 22.23 | 1 | No approval |
| CUTTING WHEEL 7" | 1 | No approval |
| D.E. SPANNER SET | 1 | No approval |
| D/A WITH VALVE GUARD | 1 | No approval |
| DAPHRAGM-PTFE FOR DOSING PUMP | 1 | No approval |
| DEFOAMER-SD,M | 1 | No approval |
| DIAPHRAGM-PTFE FOR DOSING PUMP | 1 | No approval |
| DIESEI | 1 | No approval |
| DIETROL | 1 | No approval |
| DIGITAL AMMETR | 1 | No approval |
| DISEL | 1 | No approval |
| DISSOLVED ACETYIENE | 1 | No approval |
| DOBEL SIDE 40 MM*50 MTR DST | 1 | No approval |
| DOCTORING SYSTEM  ASSEMBLY | 1 | No approval |
| DOCTORING SYSTEM SSEMBLY | 1 | No approval |
| DOME ELEMENT FOR 200NB DOME VALVE 84313990 | 1 | No approval |
| DOOR LOCK | 1 | No approval |
| DOUBLE SIDE | 1 | No approval |
| DOUBLE SIDE 40MM*50MTR | 1 | No approval |
| DOUBLE SIDE 50MM X 50MTR DST | 1 | No approval |
| DOUBLE SIDE 50MMX50MTR DST | 1 | No approval |
| DRILL CHUCK & KEY | 1 | No approval |
| DRILL CHUCK & KEY WITH ARBOR | 1 | No approval |
| EARTH ROD FOR 33KV HT | 1 | No approval |
| EBONITE--PM-3 SCREEN ROLL | 1 | No approval |
| ECO RISE COPIER | 1 | No approval |
| ECO RISE COPIER 70 GSM | 1 | No approval |
| EDGE PROJECTOR | 1 | No approval |
| EDGE PROTECTOR KAYGAON | 1 | No approval |
| EDGE PROTECTOR SIZE 50*50*2*3800 MM | 1 | No approval |
| EDGE PROTECTOR-KAYGAON size 50*50*2*3210 mm | 1 | No approval |
| EISI AIR COMPRESSOR | 1 | No approval |
| ELECTRC MOTOR | 1 | No approval |
| ELECTRIC MOTOR | 1 | No approval |
| ELECTRIC MOTOR 10 HP | 1 | No approval |
| ELECTRIC MOTOR 7.5 HP | 1 | No approval |
| ELECTRIC MOTOR REPAIR 120 HP | 1 | No approval |
| ELECTRICAL MOTOR 3 HP | 1 | No approval |
| ELECTRICAL RUBBER MAT | 1 | No approval |
| ELECTRONIC THICKNESS GAUGE | 1 | No approval |
| ELGI AIR FILTER ELEMENT | 1 | No approval |
| ELGI AIR FILTER ELEMENT E30-37 | 1 | No approval |
| ELGI MAKE OIL FILTER ELEMENT | 1 | No approval |
| ELGI MAKE THARMAL VALVE ELEMENT F3. 75 DE | 1 | No approval |
| ELGI MAKE VALVES KIT | 1 | No approval |
| ELGI NEURON | 1 | No approval |
| ELGI SPIN ON OIL | 1 | No approval |
| EMERY PAPER | 1 | No approval |
| ENAMEL SMOKE GREY | 1 | No approval |
| ENDURA V BEIT SPC 4150 | 1 | No approval |
| ENDURA V BELT C 150 | 1 | No approval |
| ENDURA V BELT SPC - 5300 | 1 | No approval |
| EPOXY DOCTOR BALDE 80X3X3935MM | 1 | No approval |
| ETN IMPELLER | 1 | No approval |
| EXIDE DRIVE 100 L/R BATTERY | 1 | No approval |
| Edge Protector size 50*50*2*3210mm | 1 | No approval |
| FDZN30C2NDKSSOL | 1 | No approval |
| FENNER BELT SPA  -4000 | 1 | No approval |
| FENNER GREEN V BELT | 1 | No approval |
| FENNER POLLY F PLUS V BELT | 1 | No approval |
| FENNER TAPER LOCK PULLEY | 1 | No approval |
| FENNER V BELT SPB | 1 | No approval |
| FENNEVER V BELT | 1 | No approval |
| FETO MAKE PLASTIC | 1 | No approval |
| FILLED VACCUM | 1 | No approval |
| FILTER BAG | 1 | No approval |
| FLOW CANTROL | 1 | No approval |
| FLOW RATE TOTALIZER MFC-9611 I/P;4-20ma/proxy. | 1 | No approval |
| FS 120 9 VP N 60479/72994 | 1 | No approval |
| FS 120.9VP | 1 | No approval |
| FUSE | 1 | No approval |
| G I HEX BOLT M6 * 25 | 1 | No approval |
| GAS NOZZLE | 1 | No approval |
| GEARBOX RTD | 1 | No approval |
| GEARED WHEEL | 1 | No approval |
| GEE GRINOX 9L E 309L | 1 | No approval |
| GOGGLES | 1 | No approval |
| GOLDEN YELLOW KPM | 1 | No approval |
| GRAPHITE GLAND | 1 | No approval |
| GREASE GUN LEVER OPRETED | 1 | No approval |
| GREASE LGHP | 1 | No approval |
| GREASE LITHOPLEX | 1 | No approval |
| GRINDING -PM3 WIRE ROLL | 1 | No approval |
| HEX BOIT1/2X11/2 | 1 | No approval |
| HEX BOL HT M8 X 25 UNB | 1 | No approval |
| HEX BOLT | 1 | No approval |
| HEX BOLT H.T.M30*150 UNB | 1 | No approval |
| HIRA PETROLIUM | 1 | No approval |
| HITACHI AC | 1 | No approval |
| HN HRC 400 AFUSELINKS SIZE | 1 | No approval |
| HOSE M19 | 1 | No approval |
| HOUR METER | 1 | No approval |
| HP SWITCH | 1 | No approval |
| HSS RD.TOOL BIT 1/2" * 6 " MIRANDA | 1 | No approval |
| HYDRAULIC CYLANDER REPAIRING | 1 | No approval |
| HYDRAULIC CYLENDER REPAIRING | 1 | No approval |
| HYDRAULIC OIL 1 LTR | 1 | No approval |
| HYDRAULIC REPAIRING | 1 | No approval |
| HYFLEX SYNTGETIC FABRIC SIZE 18.6400*2.8600 M | 1 | No approval |
| HYFLEX SYNTHETIC FABRIC | 1 | No approval |
| HYFLEX SYNTHETIC FABRIC size32.0000*2.8200 m | 1 | No approval |
| IMPACT ROTOR | 1 | No approval |
| INBUILT AIR VENT | 1 | No approval |
| INDION 5635 | 1 | No approval |
| INDION2820 | 1 | No approval |
| ITEM CODE 59006627CENTRIFUGAL | 1 | No approval |
| ITEM CODE.59006452 | 1 | No approval |
| IVAX FLOC 551 | 1 | No approval |
| IVAX SURFSIZE E | 1 | No approval |
| IVAX SURFSIZE E DRUNS 20*220 | 1 | No approval |
| J&J MAKE SLEEVE | 1 | No approval |
| JUNCTION BOX | 1 | No approval |
| KHADAMEETH 680 | 1 | No approval |
| KNITE TO SHARP | 1 | No approval |
| KNITTED GLOVES | 1 | No approval |
| LABOUR JOB ONLY | 1 | No approval |
| LED FLOOD LIGHT 50W | 1 | No approval |
| LED FLOOD LIGHT FIXTURE 50W | 1 | No approval |
| LED HIBAY | 1 | No approval |
| LED LAMP 220V | 1 | No approval |
| LLDPE STERTCH WRAP FILM-HG 500MM | 1 | No approval |
| LOCK NUT MB 9 KM 9 | 1 | No approval |
| LOCTITE 596 | 1 | No approval |
| LOCTITE 596 [300ML] | 1 | No approval |
| LOGITECH MK120 USB KEY BORD AND MOUSE COMBO | 1 | No approval |
| LVAX SURFSIZE E | 1 | No approval |
| M S / S S SEMLESS PIPE MTR 7304 | 1 | No approval |
| M S /S S &G I ERW PIPE 7306 | 1 | No approval |
| M S /S S SEMLESS PIPE | 1 | No approval |
| M S /S S SEMLESS PIPE 168*132*300-1 | 1 | No approval |
| M S BARS | 1 | No approval |
| M S BRACKET | 1 | No approval |
| M S HEX BOLT 1/2"*1.1/2` KG | 1 | No approval |
| M S HEX BOLT 3/8"*3" KG | 1 | No approval |
| M S HEX NUT 3/8 | 1 | No approval |
| M S PIPE | 1 | No approval |
| M S PIPE 73066100 | 1 | No approval |
| M S PLATE | 1 | No approval |
| M.S /S.S PIPE FITTING/FLAGE/ELBOW/BEND | 1 | No approval |
| M.S,PLAIN WASHER | 1 | No approval |
| M.S. HEX NUT | 1 | No approval |
| M.S./S.S.PIPE FITTING | 1 | No approval |
| M.S./S.S.PIPE FITTING/FLANGE/ELBOW/BENDss304 redus | 1 | No approval |
| M.S./S.S.and G.I.ERW PIPE (MTR)7306 | 1 | No approval |
| M/S-S.S. PIPE FITTING | 1 | No approval |
| MAGNUM EXPORT | 1 | No approval |
| MAGNUM EXPORT QUALITY | 1 | No approval |
| MAIZE (CORN) | 1 | No approval |
| MAIZE (CORN)STARCH -50 KG--(500 Bag) | 1 | Raw material |
| MAIZE STARCH & STARCH POWER | 1 | Raw material |
| MAIZE STARCH POWDAR | 1 | Raw material |
| MAIZE STARCH POWDES | 1 | Raw material |
| MAIZE STARCH POWDWR | 1 | Raw material |
| MAIZE STRACH | 1 | Raw material |
| MAIZE STRACH POWDER | 1 | Raw material |
| MAKHARIYA MATOR | 1 | No approval |
| MALE CONNECTOR 1/4"* 8 P U | 1 | No approval |
| MANGALAM 6013 SIZE 4X450L | 1 | No approval |
| MATEL EXPANDER | 1 | No approval |
| MCB 10KA | 1 | No approval |
| MECHANICAL SEAL | 1 | No approval |
| MHOMSKXD30500H | 1 | No approval |
| MIZE STARCH POWDER | 1 | Raw material |
| MOROR 5 HP 2900 RPM | 1 | No approval |
| MOTER CGL | 1 | No approval |
| MOTOR 40 HP 1440 RPM | 1 | No approval |
| MOTOR 40 HP 1480 RPM | 1 | No approval |
| MOVI 32 GLAND | 1 | No approval |
| MOVITEC VCF | 1 | No approval |
| MUSHROOM PUSH BUTTON | 1 | No approval |
| NELES | 1 | No approval |
| NIPPPLE | 1 | No approval |
| NS/S.S.-GI PIPE | 1 | No approval |
| NYLON BRUSH | 1 | No approval |
| NYLON ROPE AND KGS | 1 | No approval |
| ODS SW 20WAY GE MAKE | 1 | No approval |
| OIL COOLING SYSTEM | 1 | No approval |
| OIL SEAL 70 DIA KIT | 1 | No approval |
| OIL SEAL M45X 55X7 | 1 | No approval |
| OIL SEAL M80X 100X13 | 1 | No approval |
| OILSEAL | 1 | No approval |
| OVEN HOT REPAIR SERVICE LEB OVEN COLL CHANGE TEPRI | 1 | No approval |
| P.U. TUBE | 1 | No approval |
| P.U. TUBE 6.5*10 MM | 1 | No approval |
| PACKING SAYLE 1300 16 MM | 1 | No approval |
| PACMAAN STYLE 045 | 1 | No approval |
| PAPER GOLD81*25kg | 1 | No approval |
| PARTS OF PULP & PAPER MACHINARY SPARES | 1 | No approval |
| PB  N GN P/NIL 80157 | 1 | No approval |
| PB/COPPER/BRASS SHEET/STRIP | 1 | No approval |
| PCB FOR BURSTING STRENGTH TESTER | 1 | No approval |
| PEDESTAL | 1 | No approval |
| PEPAIR SERVICE | 1 | No approval |
| PET STEAP GREEN | 1 | No approval |
| PET STRAP GREEN[15 MM] | 1 | No approval |
| PH ELECTRODE 0-14PH | 1 | No approval |
| PHOTO ELECTRIC SENSER | 1 | No approval |
| PIN AXEL LOADER | 1 | No approval |
| PIPE 7306 12 MM | 1 | No approval |
| PM 2 TAMBOUR ROLL | 1 | No approval |
| PM 2 WIRE ROLL | 1 | No approval |
| PM 3 SCREEN ROLL 26/20952 | 1 | No approval |
| PM 3 SIZE PRESS MICROOCK ROLL | 1 | No approval |
| PM 3 TOP WIRE ROLL | 1 | No approval |
| PM CHEST AGI BEARING COVER FRONT COVER | 1 | No approval |
| PM-3 SIZE PRESS RUBBER | 1 | No approval |
| PM-3 lump breaker Roll | 1 | No approval |
| PNEUMATIC CYLINDER REPAIRING | 1 | No approval |
| PNEUMATIK FLOW CONTROL VALVE SIZE 1/4" BSP | 1 | No approval |
| POINTED CHISEL DEWALT MAKE | 1 | No approval |
| POIY AIUMINIUM CHLORIDE | 1 | No approval |
| POLY ALUMINIUM CHIPRIDE | 1 | No approval |
| POLY ALUMINIUM CLORIDE | 1 | No approval |
| POLY ALUMINUM CHOLRIDE | 1 | No approval |
| POTONIAL METER | 1 | No approval |
| PPER GOLD | 1 | No approval |
| PPR BALL VALVE 3`` | 1 | No approval |
| PREFILTER ELEMENT | 1 | No approval |
| PRESSURE TRANSMITTER | 1 | No approval |
| PROVIDING &FIXING ALUMINIUM SLIDING WINDOWS | 1 | No approval |
| PUSH BUTTEN | 1 | No approval |
| PUSH BUTTON | 1 | No approval |
| PVC SOLUTION 1 LTR TIN | 1 | No approval |
| QUICK EXHAUST VALVE | 1 | No approval |
| QUICK EXHAUST VALVE STANDERD HEAVY DUTY | 1 | No approval |
| REFACTORY BED MATERIAL | 1 | No approval |
| REFLEX GAUGE GLASS | 1 | No approval |
| REFRACTORY BED MATERIAL | 1 | No approval |
| REPAAIRING SERVICING OF | 1 | No approval |
| REPAIR SARVICE SIEMENS MAKE 45 KW/60 HPLED WAIR CH | 1 | No approval |
| REPAIRING CHARGESFOR | 1 | No approval |
| REPALRNG | 1 | No approval |
| REWAINDING CORE PIPE | 1 | No approval |
| RGA 20 S 3 CT APFC RELAY | 1 | No approval |
| ROTA ALAM WITH BUGGER 110 V A C | 1 | No approval |
| ROTARY JOINT | 1 | No approval |
| ROTARY SINGNAL LAMP | 1 | No approval |
| RUBAR | 1 | No approval |
| RUBBRE HAND GLOVER | 1 | No approval |
| S S ALLEN BOLT M20*100 | 1 | No approval |
| S S CR SHEET/S S S PLATE 7219 | 1 | No approval |
| S S FLEXIBLE HOSE | 1 | No approval |
| S S HOSE CLAMP | 1 | No approval |
| S S PRESSURE GAGE | 1 | No approval |
| S S SCREEN PLATE | 1 | No approval |
| S S TEE 1/2 " | 1 | No approval |
| S s TUBE BENDER 3 MM TO 32 MM | 1 | No approval |
| S.S. HAX BOLT | 1 | No approval |
| S.S. RACER BALL VALVE 1.1/4`` | 1 | No approval |
| S.S. WIREMESH 316 L | 1 | No approval |
| S.S.,STUD BOLT 16*1000 | 1 | No approval |
| S.S.ALLEN BOLT M10*50 | 1 | No approval |
| S.S.BALL VALVE | 1 | No approval |
| S.S.RACER BALL VALVE | 1 | No approval |
| SAGO BROKEN | 1 | No approval |
| SCREEN PLATE | 1 | No approval |
| SCREEN PLATE FOR PULPER | 1 | No approval |
| SEFETY BOARD WITH LAMINATION | 1 | No approval |
| SERVICE AND MAINTENENCE | 1 | No approval |
| SERVICE CHARGES | 1 | No approval |
| SERVICE CHARGES FOR FORKLIFT | 1 | No approval |
| SERVO VILTAGE STABILIZER | 1 | No approval |
| SERVOGEM EP 2X182 KG | 1 | No approval |
| SERVOGEN EP 2X-182 KG DRM | 1 | No approval |
| SHARE PIN | 1 | No approval |
| SIEMENS MAKE 15 HPrewinding as per repair | 1 | No approval |
| SILICON DOME SEAL | 1 | No approval |
| SLAT CARRIER | 1 | No approval |
| SLAT CONVEYOR PIN` | 1 | No approval |
| SMR 628 J AND J | 1 | No approval |
| SODIUM  HYDRO SULPHITE | 1 | No approval |
| SODIUM CHLORITE 7.50 % | 1 | No approval |
| SODIUM HYDRO SULPHITE | 1 | No approval |
| SOLENOIDE VALVE | 1 | No approval |
| SPARE PRESUURE PLATE FOR F80 | 1 | No approval |
| SPARES | 1 | No approval |
| SPARES FOR PAPER MACHINE | 1 | No approval |
| SPREDER LINKS SRT FOR FP DPX160A | 1 | No approval |
| SPRING STEEL WIREMESH | 1 | No approval |
| SS HER BOIT 3;8 | 1 | No approval |
| SS HEX BOLT    10MM*25MM | 1 | No approval |
| SS RAUND ANGLE | 1 | No approval |
| ST/104II NYLON DOUBLE BRAID ROPE | 1 | No approval |
| STARBLAZE 6013 3.15*350 MM | 1 | No approval |
| STARBLAZE 6013 3015*350 MM | 1 | No approval |
| STAWELD 240 SUPER SIZE | 1 | No approval |
| STEEL TUBU AS UNDER | 1 | No approval |
| STREET LIGHT     40 W COB | 1 | No approval |
| SUPER PAPER | 1 | No approval |
| SUPER STAINLESS | 1 | No approval |
| SUPER STANLESS | 1 | No approval |
| SUPERON SUPER STAINLESS 308 L | 1 | No approval |
| SUPERON SUPER STAINLESS 308L SIZE.3.15X350MM | 1 | No approval |
| T/C K-TYPE 12.7MM X1000MM 1/2; BSP ADJ | 1 | No approval |
| TAPE 40 MM*50 MTR | 1 | No approval |
| TAPE SIZE 48 MM | 1 | No approval |
| TAPER LOCK PILLEY | 1 | No approval |
| TATA SHOVEL | 1 | No approval |
| TEXMO MAKE 3HP 29 RPM TAG 63 | 1 | No approval |
| TOP PLATE FOR 200 NB | 1 | No approval |
| TRAN AUX SWI 1 NO | 1 | No approval |
| TUBE LIGHT | 1 | No approval |
| TURBO IMPELLER | 1 | No approval |
| TYRE PRESSING | 1 | No approval |
| U 2 BIG BASI | 1 | No approval |
| U PVC PIPE 4" | 1 | No approval |
| UCP 214 CHINA | 1 | No approval |
| ULTRAGEAR TPS FHD GAMING | 1 | No approval |
| V BELT B46 | 1 | No approval |
| VALVE BODY WITH SCHRADER VALVE FITTED INSIDE | 1 | No approval |
| VERTEX MAKE DIGITAL | 1 | No approval |
| VYTAL CFR 2302B POWDER 25KG*1200 bag | 1 | No approval |
| WASTE KRAFT | 1 | Raw material |
| WASTE KRAFT PAPER | 1 | Raw material |
| WASTE PAPER CORE PIPE | 1 | Raw material |
| WASTE PAPER` | 1 | Raw material |
| WATER PAPER | 1 | No approval |
| WD-40 SPRAY | 1 | No approval |
| WEIGHING SCALE | 1 | No approval |
| WELDING MACHINE REPEAR | 1 | No approval |
| WHEEL BARROW | 1 | No approval |
| WIRE ROPE 12MM | 1 | No approval |
| WL 65BEARING BRACKET | 1 | No approval |
| WODEN PLUG | 1 | No approval |
| WOODEN PIUG | 1 | No approval |
| bison wall putty(bag) | 1 | No approval |
| blade | 1 | No approval |
| fenner belt | 1 | No approval |
| size 1.5*16 | 1 | No approval |
| size70 | 1 | No approval |
| solt (khada mith) | 1 | No approval |

G1 verification: the wizard regression failed on the missing note before implementation, then passed through save. The database route test covers seeded picker names and manual UNKNOWN_MASTER. Rust 50, Vitest 215, TypeScript clean. Files include the raw-grade migration, handlers and role route tests, receiving wizard and tests, Admin master screen, navigation and HTTP adapter.

G1 backend follow-up: an authenticated API test uses the real create-visit route with a test-only successful DataMan prefill and disposable PostgreSQL. It verifies sync-created visits save when the material is unapproved and when the supplier is unapproved, and that a manual entry with the same unknown material is rejected with 422 UNKNOWN_MASTER. The focused database test passed. Files: handlers.rs, main.rs, role_routes_test.rs.

## G2 · Supplier approval

The baseline migration approved every supplier. The additive supplier migration replaces baseline approvals using sync-created visits with an approved raw material and an arrival in the preceding 365 days. Existing named Admin approvals and inactive records are preserved. The same approved-master function serves manual validation and the picker. DataMan-confirmed entries retain their bypass. The database regression reproduces an engineering vendor and a stale supplier appearing in the picker, and checks both are excluded while NOORANI TRADERS remains.

### Qualifying suppliers at inventory time

| Supplier | Raw-material deliveries |
| --- | ---: |
| AKANKSHA PACKS- CREDITORS | 7 |
| AKANKSHA PLAST-N-PRINT PVT LTD- CRS | 6 |
| AKASHDEEP TRADERS | 568 |
| ALIGN COMPONENTS PVT. LTD. (BUII) CR. | 1 |
| AMASHA LIMITED | 31 |
| ANAS ENTERPRISES | 6 |
| BINDAL TRADING | 81 |
| BVJ BOARD MILL | 2 |
| CELLMARK INC | 9 |
| CELLMARK NETHERLANDS BV | 55 |
| CIPARO BV | 90 |
| CONAPI | 20 |
| CVB ECOLOGISTICS | 10 |
| DISHIKA ENTERPRISES | 9 |
| ECO TRADE | 9 |
| ECOGREEN KRAFT PACK PVT LTD- CRS | 1 |
| GERIAL CONSULTADORIA ENGENHARIA REP PORTUGAL | 22 |
| GP HARMON RECYCLING LLC | 31 |
| GREENPACK INDUSTRIES - Creditors | 5 |
| JRD SCRAPTOR INDUSTRIES | 126 |
| KACCHI SCRAP MERCHANT | 13 |
| LCI-LAVORAZIONE CARTA RICICLATA ITALIANA | 20 |
| MAHESHWARI AGENCY | 6 |
| MELOSCH EXPORT SRL (ITALY) | 15 |
| METRO PAPERS | 2 |
| Mariya Enterprises | 65 |
| NOORANI PAPERS | 2 |
| NOORANI TRADERS | 37 |
| OCEAN LINE FZE | 10 |
| P J TRADING COMPANY | 76 |
| PAACK IN INDIA | 37 |
| PATEL ENTERPRISES | 87 |
| PAWAN PUTRA ENTERPRISES | 23 |
| RAJA AND CO | 2 |
| RECYCLING UK LTD | 10 |
| RITWIK ENTERPRISES | 129 |
| S A ENTERPRISES | 21 |
| S A ENTERPRISES - NEW | 13 |
| SAHYADRI STARCH & INDUSTRIES PRIVATE LIMITED | 1 |
| SALIK ENTERPRISES | 30 |
| SANSTAR LIMITED | 6 |
| SHRI BALAJI ASSOCIATES | 5 |
| SIMRAN INTERNATIONAL GENERAL TRADING LLC | 12 |
| Shree Umiya Traders | 19 |
| TABIEA GENERAL TRADING LLC | 10 |
| TINO TONS BV | 10 |
| TREVISAN S.P.A. | 55 |
| VEDANT PACKERS PVT LTD - CRS | 1 |
| VENKATESHWARA PAPERS PVT. LTD. | 38 |
| Vijay Traders- CRS | 263 |
| WM RECYCLE AMERICA LLC | 39 |
| XL PAPER CORE LLP | 6 |

G2 verification: Rust 51, Vitest 215, TypeScript clean. Files: supplier migration and role_routes_test.rs.

## G3 · Visit journey actor labels

TruckTracker rendered stored actor names directly. Journey rows, tooltips and return details now use the central history labels. Timeline.test.tsx renders VisitDetailPage and expands its history. It failed on erp_automation before the fix. Rust 51, Vitest 216, TypeScript clean.

## G4 · Above-limit QC acceptance

The acceptance guard returned a generic forbidden error and the decision card filtered out both acceptance choices. handlers.rs now returns ABOVE_LIMIT_NEEDS_PLANT_HEAD with the specific 403 message. QcDecision.tsx keeps the choices visible and disabled for non-Plant Head reviewers. QcDecision.test.tsx reproduced the missing buttons and checks that rejection and return remain enabled. The Rust role test checks the code, message and status. Rust 51, Vitest 217, TypeScript clean.

## G5 · Handwritten GRN

The handwritten write stored the reference and date without updating status. The additive migration backfills existing handwritten-only records. The write now returns handwritten_recorded, while official reconciliation still returns reference_recorded. The pending-official register filter covers both missing and handwritten GRNs, matching the counts. The package guard checks QC and exit independently and uses the configured GRN policy for creation, edits and submission. The same policy drives package selection in the web app.

Files include the handwritten status migration, handlers.rs, main.rs, role_routes_test.rs, the API types and adapters, status labels, register, document pages and displayFormatting.test.tsx. The new label test reproduced a render crash before the fix. Database tests cover no GRN, handwritten, official reconciliation, default rejection with the specified message, and successful package creation under both policies. Rust 51, Vitest 218, TypeScript clean.

## G6 · Signed-in footer and document-package search

The version footer was shown only on the login page, and the document-package list handler ignored its search parameter. A shared footer now shows v0.6.4 on signed-in pages, and package search matches package reference, invoice reference, and supplier for both returned rows and status counts. The mock adapter searches the same package fields.

Tests: `audited_write_role_matrix` checks API searches by package reference, invoice reference, and supplier, including matching counts. `phase2.test.ts` checks package-reference search in the mock adapter. Current verification: Rust 51, Vitest 219, TypeScript clean.

Files: backend/crates/kpmpl-api/src/handlers.rs, backend/crates/kpmpl-api/src/role_routes_test.rs, frontend/src/api/mock/mockAdapter.ts, frontend/src/api/mock/phase2.test.ts, frontend/src/components/layout/AppShell.tsx, frontend/src/features/auth/LoginPage.tsx, frontend/src/components/layout/VersionFooter.tsx.
