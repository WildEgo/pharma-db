#!/usr/bin/env python3
import csv
import json
import re

category_translations = {
    "Steroids": {
        "slug": "steroids",
        "locales": {
            "en": "Steroids",
            "pt": "Esteroides",
            "es": "Esteroides",
            "fr": "Stéroïdes"
        }
    },
    "Peptides": {
        "slug": "peptides",
        "locales": {
            "en": "Peptides",
            "pt": "Peptídeos",
            "es": "Péptidos",
            "fr": "Peptides"
        }
    },
    "Pharmaceuticals/Chemicals": {
        "slug": "pharmaceuticals-chemicals",
        "locales": {
            "en": "Pharmaceuticals/Chemicals",
            "pt": "Farmacêuticos/Químicos",
            "es": "Farmacéuticos/Químicos",
            "fr": "Produits pharmaceutiques/Chimiques"
        }
    },
    "Sarms": {
        "slug": "sarms",
        "locales": {
            "en": "SARMs",
            "pt": "SARMs",
            "es": "SARMs",
            "fr": "SARMs"
        }
    }
}

compound_data = {
    "Testosterone": {
        "slug": "testosterone",
        "aliases": ["Testosterone", "Test"],
        "locales": {
            "en": "Testosterone",
            "pt": "Testosterona",
            "es": "Testosterona",
            "fr": "Testostérone"
        }
    },
    "Boldenone": {
        "slug": "boldenone",
        "aliases": ["Boldenone"],
        "locales": {
            "en": "Boldenone",
            "pt": "Boldenona",
            "es": "Boldenona",
            "fr": "Boldénone"
        }
    },
    "Estradiol": {
        "slug": "estradiol",
        "aliases": ["Estradiol", "Oestradiol", "E2"],
        "locales": {
            "en": "Estradiol",
            "pt": "Estradiol",
            "es": "Estradiol",
            "fr": "Estradiol"
        }
    },
    "Progesterone": {
        "slug": "progesterone",
        "aliases": ["Progesterone", "P4"],
        "locales": {
            "en": "Progesterone",
            "pt": "Progesterona",
            "es": "Progesterona",
            "fr": "Progestérone"
        }
    },
    "T3 (Triiodothyronine)": {
        "slug": "t3-triiodothyronine",
        "aliases": ["T3", "Triiodothyronine", "Cytomel", "Liothyronine"],
        "locales": {
            "en": "T3 (Triiodothyronine)",
            "pt": "T3 (Tri-iodotironina)",
            "es": "T3 (Triyodotironina)",
            "fr": "T3 (Triiodothyronine)"
        }
    },
    "Trenbolone": {
        "slug": "trenbolone",
        "aliases": ["Trenbolone", "Tren"],
        "locales": {
            "en": "Trenbolone",
            "pt": "Trembolona",
            "es": "Trembolona",
            "fr": "Trenbolone"
        }
    },
    "Trestolone Acetate (MENT)": {
        "slug": "trestolone-acetate-ment",
        "aliases": ["MENT", "Trestolone", "Trestolone Acetate"],
        "locales": {
            "en": "Trestolone Acetate (MENT)",
            "pt": "Acetato de Trestolona (MENT)",
            "es": "Acetato de Trestolona (MENT)",
            "fr": "Acétate de Trestolone (MENT)"
        }
    },
    "Masteron": {
        "slug": "masteron",
        "aliases": ["Masteron", "Drostanolone", "Masto"],
        "locales": {
            "en": "Masteron",
            "pt": "Masteron",
            "es": "Masteron",
            "fr": "Masteron"
        }
    },
    "Mesterolone (Proviron)": {
        "slug": "mesterolone-proviron",
        "aliases": ["Proviron", "Mesterolone"],
        "locales": {
            "en": "Mesterolone (Proviron)",
            "pt": "Mesterolona (Proviron)",
            "es": "Mesterolona (Proviron)",
            "fr": "Mestérolone (Proviron)"
        }
    },
    "Nandrolone (Deca/NPP)": {
        "slug": "nandrolone-deca-npp",
        "aliases": ["Nandrolone", "Deca", "Deca-Durabolin", "NPP"],
        "locales": {
            "en": "Nandrolone (Deca/NPP)",
            "pt": "Nandrolona (Deca/NPP)",
            "es": "Nandrolona (Deca/NPP)",
            "fr": "Nandrolone (Deca/NPP)"
        }
    },
    "Boldenone Undecylenate (Equipoise)": {
        "slug": "boldenone-undecylenate-equipoise",
        "aliases": ["Equipoise", "Boldenone Undecylenate", "EQ"],
        "locales": {
            "en": "Boldenone Undecylenate (Equipoise)",
            "pt": "Undecilenato de Boldenona (Equipoise)",
            "es": "Undecilenato de Boldenona (Equipoise)",
            "fr": "Undécylénate de Boldénone (Equipoise)"
        }
    },
    "Dihydroboldenone (DHB)": {
        "slug": "dihydroboldenone-dhb",
        "aliases": ["DHB", "Dihydroboldenone", "1-Testosterone"],
        "locales": {
            "en": "Dihydroboldenone (DHB)",
            "pt": "Di-hidroboldenona (DHB)",
            "es": "Dihidroboldenona (DHB)",
            "fr": "Dihydroboldénone (DHB)"
        }
    },
    "Primobolan": {
        "slug": "primobolan",
        "aliases": ["Primobolan", "Methenolone", "Primo"],
        "locales": {
            "en": "Primobolan",
            "pt": "Primobolan",
            "es": "Primobolan",
            "fr": "Primobolan"
        }
    },
    "Halotestin": {
        "slug": "halotestin",
        "aliases": ["Halotestin", "Fluoxymesterone", "Halo"],
        "locales": {
            "en": "Halotestin",
            "pt": "Halotestin",
            "es": "Halotestin",
            "fr": "Halotestin"
        }
    },
    "Anadrol": {
        "slug": "anadrol",
        "aliases": ["Anadrol", "Oxymetholone", "Anapolon"],
        "locales": {
            "en": "Anadrol",
            "pt": "Anadrol",
            "es": "Anadrol",
            "fr": "Anadrol"
        }
    },
    "Dianabol": {
        "slug": "dianabol",
        "aliases": ["Dianabol", "Methandienone", "Methandrostenolone", "Dbol"],
        "locales": {
            "en": "Dianabol",
            "pt": "Dianabol",
            "es": "Dianabol",
            "fr": "Dianabol"
        }
    },
    "Turinabol": {
        "slug": "turinabol",
        "aliases": ["Turinabol", "Tbol", "Oral Turinabol", "CDMT"],
        "locales": {
            "en": "Turinabol",
            "pt": "Turinabol",
            "es": "Turinabol",
            "fr": "Turinabol"
        }
    },
    "Winstrol": {
        "slug": "winstrol",
        "aliases": ["Winstrol", "Stanozolol", "Winny"],
        "locales": {
            "en": "Winstrol",
            "pt": "Winstrol",
            "es": "Winstrol",
            "fr": "Winstrol"
        }
    },
    "Anavar": {
        "slug": "anavar",
        "aliases": ["Anavar", "Oxandrolone"],
        "locales": {
            "en": "Anavar",
            "pt": "Anavar",
            "es": "Anavar",
            "fr": "Anavar"
        }
    },
    "Superdrol": {
        "slug": "superdrol",
        "aliases": ["Superdrol", "Methasterone"],
        "locales": {
            "en": "Superdrol",
            "pt": "Superdrol",
            "es": "Superdrol",
            "fr": "Superdrol"
        }
    },
    "HCG (100 IU ≈ 0.01 mg / 10 μg)": {
        "slug": "hcg",
        "display_unit": "IU",
        "display_unit_ratio": 10000.0,
        "aliases": ["HCG", "Human Chorionic Gonadotropin", "Pregnyl"],
        "locales": {
            "en": "HCG (Human Chorionic Gonadotropin)",
            "pt": "HCG (Gonadotrofina Coriônica Humana)",
            "es": "HCG (Gonadotropina Coriónica Humana)",
            "fr": "HCG (Gonadotrophine Chorionique Humaine)"
        }
    },
    "Human Growth Hormone (HGH) (1mg ≈ 3 IU)": {
        "slug": "hgh",
        "display_unit": "IU",
        "display_unit_ratio": 3.0,
        "aliases": ["HGH", "Human Growth Hormone", "Somatropin"],
        "locales": {
            "en": "Human Growth Hormone (HGH)",
            "pt": "Hormônio do Crescimento Humano (HGH)",
            "es": "Hormona del Crecimiento Humano (HGH)",
            "fr": "Hormone de Croissance Humaine (HGH)"
        }
    },
    "Semaglutide": {
        "slug": "semaglutide",
        "aliases": ["Semaglutide", "Ozempic", "Wegovy", "Rybelsus"],
        "locales": {
            "en": "Semaglutide",
            "pt": "Semaglutida",
            "es": "Semaglutida",
            "fr": "Sémaglutide"
        }
    },
    "Tirzepatide (Mounjaro)": {
        "slug": "tirzepatide-mounjaro",
        "aliases": ["Tirzepatide", "Mounjaro", "Zepbound"],
        "locales": {
            "en": "Tirzepatide (Mounjaro)",
            "pt": "Tirzepatida (Mounjaro)",
            "es": "Tirzepatida (Mounjaro)",
            "fr": "Tirzépatide (Mounjaro)"
        }
    },
    "Retatrutide": {
        "slug": "retatrutide",
        "aliases": ["Retatrutide", "LY3437943"],
        "locales": {
            "en": "Retatrutide",
            "pt": "Retatrutida",
            "es": "Retatrutida",
            "fr": "Rétatrutide"
        }
    },
    "Mazdutide": {
        "slug": "mazdutide",
        "aliases": ["Mazdutide", "IBI362"],
        "locales": {
            "en": "Mazdutide",
            "pt": "Mazdutida",
            "es": "Mazdutida",
            "fr": "Mazdutide"
        }
    },
    "DNP": {
        "slug": "dnp",
        "aliases": ["DNP", "2,4-Dinitrophenol"],
        "locales": {
            "en": "DNP (2,4-Dinitrophenol)",
            "pt": "DNP (2,4-Dinitrofenol)",
            "es": "DNP (2,4-Dinitrofenol)",
            "fr": "DNP (2,4-Dinitrophénol)"
        }
    },
    "Arimidex": {
        "slug": "arimidex",
        "aliases": ["Arimidex", "Anastrozole"],
        "locales": {
            "en": "Arimidex (Anastrozole)",
            "pt": "Arimidex (Anastrozol)",
            "es": "Arimidex (Anastrozol)",
            "fr": "Arimidex (Anastrozole)"
        }
    },
    "Aromasin": {
        "slug": "aromasin",
        "aliases": ["Aromasin", "Exemestane"],
        "locales": {
            "en": "Aromasin (Exemestane)",
            "pt": "Aromasin (Exemestano)",
            "es": "Aromasin (Exemestano)",
            "fr": "Aromasin (Exémestane)"
        }
    },
    "Clenbuterol (Oral)": {
        "slug": "clenbuterol",
        "aliases": ["Clenbuterol", "Clen", "Spiropent"],
        "locales": {
            "en": "Clenbuterol",
            "pt": "Clenbuterol",
            "es": "Clebuterol",
            "fr": "Clenbutérol"
        }
    },
    "Nolvadex (Tamoxifen)": {
        "slug": "nolvadex-tamoxifen",
        "aliases": ["Nolvadex", "Tamoxifen"],
        "locales": {
            "en": "Nolvadex (Tamoxifen)",
            "pt": "Nolvadex (Tamoxifeno)",
            "es": "Nolvadex (Tamoxifeno)",
            "fr": "Nolvadex (Tamoxifène)"
        }
    },
    "Clomid": {
        "slug": "clomid",
        "aliases": ["Clomid", "Clomiphene", "Clomifene"],
        "locales": {
            "en": "Clomid (Clomiphene)",
            "pt": "Clomid (Clomifeno)",
            "es": "Clomid (Clomifeno)",
            "fr": "Clomid (Clomifène)"
        }
    },
    "Cabergoline": {
        "slug": "cabergoline",
        "aliases": ["Cabergoline", "Dostinex", "Caber"],
        "locales": {
            "en": "Cabergoline",
            "pt": "Cabergolina",
            "es": "Cabergolina",
            "fr": "Cabergoline"
        }
    },
    "Letrozole": {
        "slug": "letrozole",
        "aliases": ["Letrozole", "Femara"],
        "locales": {
            "en": "Letrozole",
            "pt": "Letrozol",
            "es": "Letrozol",
            "fr": "Létrozole"
        }
    },
    "Nebivolol": {
        "slug": "nebivolol",
        "aliases": ["Nebivolol", "Bystolic"],
        "locales": {
            "en": "Nebivolol",
            "pt": "Nebivolol",
            "es": "Nebivolol",
            "fr": "Nébivolol"
        }
    },
    "Telmistartan": {
        "slug": "telmistartan",
        "aliases": ["Telmisartan", "Micardis"],
        "locales": {
            "en": "Telmisartan",
            "pt": "Telmisartana",
            "es": "Telmisartán",
            "fr": "Telmisartan"
        }
    },
    "Tadalafil": {
        "slug": "tadalafil",
        "aliases": ["Tadalafil", "Cialis"],
        "locales": {
            "en": "Tadalafil",
            "pt": "Tadalafila",
            "es": "Tadalafilo",
            "fr": "Tadalafil"
        }
    },
    "Ostarine (MK-2866 / Enobosarm)": {
        "slug": "ostarine-mk-2866",
        "aliases": ["Ostarine", "MK-2866", "Enobosarm"],
        "locales": {
            "en": "Ostarine (MK-2866 / Enobosarm)",
            "pt": "Ostarina (MK-2866 / Enobosarm)",
            "es": "Ostarina (MK-2866 / Enobosarm)",
            "fr": "Ostarine (MK-2866 / Enobosarm)"
        }
    },
    "Ligandrol (LGD-4033)": {
        "slug": "ligandrol-lgd-4033",
        "aliases": ["Ligandrol", "LGD-4033", "VK5211", "Anabolicum"],
        "locales": {
            "en": "Ligandrol (LGD-4033)",
            "pt": "Ligandrol (LGD-4033)",
            "es": "Ligandrol (LGD-4033)",
            "fr": "Ligandrol (LGD-4033)"
        }
    },
    "Andarine (S4)": {
        "slug": "andarine-s4",
        "aliases": ["Andarine", "S4", "GTx-007"],
        "locales": {
            "en": "Andarine (S4)",
            "pt": "Andarina (S4)",
            "es": "Andarina (S4)",
            "fr": "Andarine (S4)"
        }
    },
    "Testolone (RAD-140)": {
        "slug": "testolone-rad-140",
        "aliases": ["Testolone", "RAD-140", "RAD140"],
        "locales": {
            "en": "Testolone (RAD-140)",
            "pt": "Testolona (RAD-140)",
            "es": "Testolona (RAD-140)",
            "fr": "Testolone (RAD-140)"
        }
    },
    "Cardarine (GW-501516)": {
        "slug": "cardarine-gw-501516",
        "aliases": ["Cardarine", "GW-501516", "Endurobol"],
        "locales": {
            "en": "Cardarine (GW-501516)",
            "pt": "Cardarina (GW-501516)",
            "es": "Cardarina (GW-501516)",
            "fr": "Cardarine (GW-501516)"
        }
    },
    "S-23": {
        "slug": "s-23",
        "aliases": ["S-23", "S23"],
        "locales": {
            "en": "S-23",
            "pt": "S-23",
            "es": "S-23",
            "fr": "S-23"
        }
    },
    "Insulin": {
        "slug": "insulin",
        "display_unit": "IU",
        "display_unit_ratio": 28.8,
        "aliases": ["Insulin"],
        "locales": {
            "en": "Insulin",
            "pt": "Insulina",
            "es": "Insulina",
            "fr": "Insuline"
        }
    },
    "Melanotan II": {
        "slug": "melanotan-ii",
        "aliases": ["Melanotan II", "Melanotan 2", "MT-II", "MT2"],
        "locales": {
            "en": "Melanotan II",
            "pt": "Melanotana II",
            "es": "Melanotán II",
            "fr": "Mélanotan II"
        }
    },
    "Bremelanotide (PT-141)": {
        "slug": "bremelanotide-pt-141",
        "aliases": ["Bremelanotide", "PT-141", "Vyleesi"],
        "locales": {
            "en": "Bremelanotide (PT-141)",
            "pt": "Bremelanotida (PT-141)",
            "es": "Bremelanotida (PT-141)",
            "fr": "Brémélanotide (PT-141)"
        }
    },
    "BPC-157": {
        "slug": "bpc-157",
        "aliases": ["BPC-157", "BPC157", "Body Protection Compound 157"],
        "locales": {
            "en": "BPC-157",
            "pt": "BPC-157",
            "es": "BPC-157",
            "fr": "BPC-157"
        }
    },
    "TB-500": {
        "slug": "tb-500",
        "aliases": ["TB-500", "TB500", "Thymosin Beta-4 Fragment"],
        "locales": {
            "en": "TB-500",
            "pt": "TB-500",
            "es": "TB-500",
            "fr": "TB-500"
        }
    },
    "IGF-1": {
        "slug": "igf-1",
        "aliases": ["IGF-1", "IGF1", "Somatomedin C", "Mecasermin"],
        "locales": {
            "en": "IGF-1",
            "pt": "IGF-1",
            "es": "IGF-1",
            "fr": "IGF-1"
        }
    },
    "GHK-Cu": {
        "slug": "ghk-cu",
        "aliases": ["GHK-Cu", "Copper Peptide", "Copper Tripeptide-1", "GHK-Copper"],
        "locales": {
            "en": "GHK-Cu",
            "pt": "GHK-Cu",
            "es": "GHK-Cu",
            "fr": "GHK-Cu"
        }
    },
    "Ipamorelin": {
        "slug": "ipamorelin",
        "aliases": ["Ipamorelin", "IPA", "NNC 26-0161"],
        "locales": {
            "en": "Ipamorelin",
            "pt": "Ipamorelina",
            "es": "Ipamorelina",
            "fr": "Ipamoréline"
        }
    },
    "MOTS-c": {
        "slug": "mots-c",
        "aliases": ["MOTS-c", "MOTS c", "Mitochondrial ORF of the 12S rRNA type-c"],
        "locales": {
            "en": "MOTS-c",
            "pt": "MOTS-c",
            "es": "MOTS-c",
            "fr": "MOTS-c"
        }
    }
}

type_translations = {
    "Enanthate": {"en": "Enanthate", "pt": "Enantato", "es": "Enantato", "fr": "Énanthate"},
    "Cypionate": {"en": "Cypionate", "pt": "Cipionato", "es": "Cipionato", "fr": "Cypionate"},
    "Propionate": {"en": "Propionate", "pt": "Propionato", "es": "Propionato", "fr": "Propionate"},
    "Undecanoate (Caster Oil)": {"en": "Undecanoate (Castor Oil)", "pt": "Undecanoato (Óleo de Rícino)", "es": "Undecanoato (Aceite de Ricino)", "fr": "Undécanoate (Huile de Ricin)"},
    "Undecanoate (MCT Oil)": {"en": "Undecanoate (MCT Oil)", "pt": "Undecanoato (Óleo MCT)", "es": "Undecanoato (Aceite MCT)", "fr": "Undécanoate (Huile MCT)"},
    "Trestolone": {"en": "Trestolone", "pt": "Trestolona", "es": "Trestolona", "fr": "Trestolone"},
    "Undecanoate (Oral)": {"en": "Undecanoate (Oral)", "pt": "Undecanoato (Oral)", "es": "Undecanoato (Oral)", "fr": "Undécanoate (Oral)"},
    "Phenylpropionate": {"en": "Phenylpropionate", "pt": "Fenilpropionato", "es": "Fenilpropionato", "fr": "Phénylpropionate"},
    "Isocaproate": {"en": "Isocaproate", "pt": "Isocaproato", "es": "Isocaproato", "fr": "Isocaproate"},
    "Suspension": {"en": "Suspension", "pt": "Suspensão", "es": "Suspensión", "fr": "Suspension"},
    "Decanoate": {"en": "Decanoate", "pt": "Decanoato", "es": "Decanoato", "fr": "Décanoate"},
    "Gel (Testogel/Androgel)": {"en": "Gel (Testogel/Androgel)", "pt": "Gel (Testogel/Androgel)", "es": "Gel (Testogel/Androgel)", "fr": "Gel (Testogel/Androgel)"},
    "Test Base (Sublingual)": {"en": "Test Base (Sublingual)", "pt": "Base de Testosterona (Sublingual)", "es": "Base de Testosterona (Sublingual)", "fr": "Base de Testostérone (Sublinguale)"},
    "Topical (EstroGel)": {"en": "Topical (EstroGel)", "pt": "Tópico (EstroGel)", "es": "Tópico (EstroGel)", "fr": "Topique (EstroGel)"},
    "Valerate": {"en": "Valerate", "pt": "Valerato", "es": "Valerato", "fr": "Valérate"},
    "Oral": {"en": "Oral", "pt": "Oral", "es": "Oral", "fr": "Oral"},
    "Vaginal": {"en": "Vaginal", "pt": "Vaginal", "es": "Vaginal", "fr": "Vaginal"},
    "Acetate": {"en": "Acetate", "pt": "Acetato", "es": "Acetato", "fr": "Acétate"},
    "Hexahydrobenzylcarbonate": {"en": "Hexahydrobenzylcarbonate", "pt": "Hexahidrobenzilcarbonato", "es": "Hexahidrobenzilcarbonato", "fr": "Hexahydrobenzylcarbonate"},
    "Injectable": {"en": "Injectable", "pt": "Injetável", "es": "Inyectable", "fr": "Injectable"},
    "Injections (Ozempic/Wegovy)": {"en": "Injections (Ozempic/Wegovy)", "pt": "Injeções (Ozempic/Wegovy)", "es": "Inyecciones (Ozempic/Wegovy)", "fr": "Injections (Ozempic/Wegovy)"},
    "Oral (Rybelsus)": {"en": "Oral (Rybelsus)", "pt": "Oral (Rybelsus)", "es": "Oral (Rybelsus)", "fr": "Oral (Rybelsus)"},
    "Regular (Human)": {"en": "Regular (Human)", "pt": "Regular (Humana)", "es": "Regular (Humana)", "fr": "Régulière (Humaine)"},
    "Lispro (Humalog)": {"en": "Lispro (Humalog)", "pt": "Lispro (Humalog)", "es": "Lispro (Humalog)", "fr": "Lispro (Humalog)"},
    "Aspart (NovoLog)": {"en": "Aspart (NovoLog)", "pt": "Aspart (NovoLog)", "es": "Asparta (NovoLog)", "fr": "Aspart (NovoLog)"},
    "Glulisine (Apidra)": {"en": "Glulisine (Apidra)", "pt": "Glulisina (Apidra)", "es": "Glulisina (Apidra)", "fr": "Glulisine (Apidra)"},
    "NPH (Isophane)": {"en": "NPH (Isophane)", "pt": "NPH (Isofana)", "es": "NPH (Isofana)", "fr": "NPH (Isophane)"},
    "Glargine (Lantus)": {"en": "Glargine (Lantus)", "pt": "Glargina (Lantus)", "es": "Glargina (Lantus)", "fr": "Glargine (Lantus)"},
    "Detemir (Levemir)": {"en": "Detemir (Levemir)", "pt": "Detemir (Levemir)", "es": "Detemir (Levemir)", "fr": "Détémir (Levemir)"},
    "Degludec (Tresiba)": {"en": "Degludec (Tresiba)", "pt": "Degludeca (Tresiba)", "es": "Degludeca (Tresiba)", "fr": "Dégludec (Tresiba)"},
    "IGF-1 (Mecasermin)": {"en": "IGF-1 (Mecasermin)", "pt": "IGF-1 (Mecasermina)", "es": "IGF-1 (Mecasermina)", "fr": "IGF-1 (Mécasermine)"},
    "IGF-1 LR3": {"en": "IGF-1 LR3", "pt": "IGF-1 LR3", "es": "IGF-1 LR3", "fr": "IGF-1 LR3"},
    "IGF-1 DES": {"en": "IGF-1 DES", "pt": "IGF-1 DES", "es": "IGF-1 DES", "fr": "IGF-1 DES"}
}

models_list = [
    {
        "id": "basic",
        "name": "Basic",
        "description": "One-compartment exponential elimination model C(t) = C0 * 2^(-t / t1/2). Uses half-life only.",
        "parameters": ["half_life"]
    },
    {
        "id": "advanced",
        "name": "Advanced",
        "description": "Two-compartment Bateman pharmacokinetic model with first-order absorption and elimination. Calibrated from half-life, Cmax, Tmax, and bioavailability.",
        "parameters": ["half_life", "cmax", "tmax", "bioavailability"]
    },
    {
        "id": "advanced_linear_regression",
        "name": "Advanced + Linear Regression",
        "description": "Advanced Bateman pharmacokinetic model with absorption and clearance calibrated via linear regression against human clinical study concentration timepoints.",
        "parameters": ["half_life", "cmax", "tmax", "bioavailability"]
    }
]

def parse_num(val):
    if not val or val in ('---', 'n/a'):
        return None
    val = val.replace(',', '').strip()
    try:
        return float(val)
    except:
        return None

def parse_model_name(val):
    val = val.strip()
    if val == '---':
        return None
    lines = [l.strip() for l in val.split('\n') if l.strip()]
    return lines[0] if lines else None

def get_source_type(url):
    if not url:
        return "note"
    u = url.lower()
    if "pubmed.ncbi.nlm.nih.gov" in u:
        return "pubmed"
    if "ncbi.nlm.nih.gov/pmc" in u or "pmc.ncbi.nlm.nih.gov" in u:
        return "pubmed_central"
    if "wikipedia.org" in u:
        return "encyclopedia"
    if "fda.gov" in u or "ema.europa.eu" in u or "bayer.com" in u:
        return "regulatory_prescribing_info"
    if "sciencedirect.com" in u or "springer.com" in u or "oup.com" in u or "physiology.org" in u:
        return "peer_reviewed_journal"
    return "scientific_study"

def get_source_title(url, notes):
    if not url:
        return notes[:50] if notes else "Reference Note"
    m = re.search(r'pubmed\.ncbi\.nlm\.nih\.gov/(\d+)', url)
    if m:
        return f"PubMed ID {m.group(1)}"
    m = re.search(r'articles/(PMC\d+)', url)
    if m:
        return f"PubMed Central {m.group(1)}"
    m = re.search(r'wikipedia\.org/wiki/([^#/?]+)', url)
    if m:
        return f"Wikipedia: {m.group(1).replace('_', ' ')}"
    m = re.search(r'doi/(?:full/)?10\.\d+/([^/?#]+)', url)
    if m:
        return f"DOI Article: {m.group(1)}"
    # Domain as fallback
    m = re.search(r'https?://(?:www\.)?([^/]+)', url)
    domain = m.group(1) if m else "Reference"
    return f"Reference ({domain})"

def main():
    with open('data/steroid_plotter.csv', newline='', encoding='utf-8') as f:
        reader = csv.DictReader(f)
        raw_rows = list(reader)

    # Categories list
    categories = []
    cat_slug_to_id = {}
    for idx, (cat_name, cat_obj) in enumerate(category_translations.items(), start=1):
        cat_slug = cat_obj["slug"]
        cat_slug_to_id[cat_slug] = idx
        categories.append({
            "id": idx,
            "name": cat_name,
            "slug": cat_slug,
            "locales": cat_obj["locales"]
        })

    # Compounds list in order of appearance
    compounds = []
    compound_name_to_id = {}
    for r in raw_rows:
        c_name = r["Compound"].strip()
        if c_name not in compound_name_to_id:
            c_id = len(compounds) + 1
            compound_name_to_id[c_name] = c_id
            c_meta = compound_data.get(c_name, {
                "slug": c_name.lower().replace(" ", "-"),
                "aliases": [c_name],
                "locales": {"en": c_name, "pt": c_name, "es": c_name, "fr": c_name}
            })
            cat_name = r["Category"].strip()
            cat_slug = category_translations[cat_name]["slug"]
            cat_id = cat_slug_to_id[cat_slug]
            compound = {
                "id": c_id,
                "category_id": cat_id,
                "category_name": cat_name,
                "category_slug": cat_slug,
                "name": c_name,
                "slug": c_meta["slug"],
                "aliases": c_meta["aliases"],
                "locales": c_meta["locales"]
            }
            # Compounds dosed in IU or another unit keep their conversion.
            if "display_unit" in c_meta:
                compound["display_unit"] = c_meta["display_unit"]
                compound["display_unit_ratio"] = c_meta["display_unit_ratio"]
            compounds.append(compound)

    # Sources registry
    sources = []
    url_to_source_id = {}

    formulations = []
    for idx, r in enumerate(raw_rows, start=1):
        c_name = r["Compound"].strip()
        c_id = compound_name_to_id[c_name]
        f_type = r["Type"].strip()
        f_name = None if f_type == "---" else f_type
        
        hl = parse_num(r["t1/2 (days)"])
        cmax = parse_num(r["Cmax"])
        tmax = parse_num(r["Tmax"])
        bio = parse_num(r["Bioavailability"])
        m_name = parse_model_name(r["Model"])
        notes = r["Sources/Notes"].strip()
        mult = r["Multiplier Used"].strip()

        # Quality
        if idx == 1:
            quality = "unverified"
        elif "Yes" in mult or "Estimated" in notes or "Cloned" in notes:
            quality = "estimated"
        elif "none of a high quality" in notes or "No good source" in notes or "No reliable" in notes:
            quality = "low_confidence"
        else:
            quality = "unverified"

        # Locales for formulation
        f_locales = None
        if f_name and f_name in type_translations:
            f_locales = type_translations[f_name]
        elif f_name:
            f_locales = {"en": f_name, "pt": f_name, "es": f_name, "fr": f_name}

        # Parse sources
        urls = re.findall(r'https?://[^\s]+', notes)
        clean_text_notes = re.sub(r'https?://[^\s]+', '', notes).strip()
        if clean_text_notes == '---':
            clean_text_notes = None

        formulation_source_ids = []
        if not urls and clean_text_notes:
            # Standalone note source
            source_id = len(sources) + 1
            sources.append({
                "id": source_id,
                "url": None,
                "title": clean_text_notes[:60],
                "notes": clean_text_notes,
                "source_type": "note"
            })
            formulation_source_ids.append(source_id)
        else:
            for u in urls:
                if u not in url_to_source_id:
                    s_id = len(sources) + 1
                    url_to_source_id[u] = s_id
                    sources.append({
                        "id": s_id,
                        "url": u,
                        "title": get_source_title(u, clean_text_notes),
                        "notes": clean_text_notes,
                        "source_type": get_source_type(u)
                    })
                formulation_source_ids.append(url_to_source_id[u])

        formulations.append({
            "id": idx,
            "compound_id": c_id,
            "name": f_name,
            "locales": f_locales,
            "half_life": hl,
            "cmax": cmax,
            "tmax": tmax,
            "bioavailability": bio,
            "model_name": m_name,
            "model_version": None,
            "multiplier_used": mult,
            "data_quality": quality,
            "notes": clean_text_notes,
            "source_ids": formulation_source_ids
        })

    seed = {
        "categories": categories,
        "compounds": compounds,
        "models": models_list,
        "sources": sources,
        "formulations": formulations
    }

    with open('data/seed.json', 'w', encoding='utf-8') as f:
        json.dump(seed, f, indent=2, ensure_ascii=False)

    print(f"Generated seed.json with:")
    print(f"  {len(categories)} categories")
    print(f"  {len(compounds)} compounds")
    print(f"  {len(models_list)} models")
    print(f"  {len(formulations)} formulations")
    print(f"  {len(sources)} sources")

if __name__ == '__main__':
    main()
