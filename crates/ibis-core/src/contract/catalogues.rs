/// Explicit searches only. Hosts are grants to check independently of the endpoint.
/// SRU indexes and Dublin Core schemas come from each service's operation=explain.
#[macro_export]
macro_rules! catalogue_table {
    ($emit:ident) => {
        $emit! {
            DNB Dnb "dnb" "Deutsche Nationalbibliothek" ["services.dnb.de"]
                "https://services.dnb.de/sru/dnb" Sru { version: "1.1", index: "dnb.woe", schema: "oai_dc" },
            BNF Bnf "bnf" "Bibliothèque nationale de France" ["catalogue.bnf.fr"]
                "https://catalogue.bnf.fr/api/SRU" Sru { version: "1.2", index: "bib.anywhere", schema: "dublincore" },
            // https://slsp.ch/en/metadata/ — the Swiss Library Service Platform, not Helveticat.
            SWISSCOVERY Swisscovery "swisscovery" "swisscovery (Swiss Library Service Platform)" ["swisscovery.slsp.ch"]
                "https://swisscovery.slsp.ch/view/sru/41SLSP_NETWORK" Sru { version: "1.2", index: "alma.all_for_ui", schema: "dc" },
            // https://open.canada.ca/en/access-our-application-programming-interface-api
            CANADA Canada "canada" "Government of Canada Open Government Portal" ["open.canada.ca"]
                "https://open.canada.ca/data/en/api/3/action/package_search" Ckan {},
            // No default destination. A lab search requires a saved configuration.
            LAB Lab "lab" "Lab" [] "" Sru { version: "1.2", index: "cql.serverChoice", schema: "dc" },
        }
    };
}

macro_rules! services {
    ($($(#[$doc:meta])* $variant:ident $id:literal,)*) => {
        /// An online service Ibis can reach while Online actions is on. Each has its
        /// own switch, off until the person turns it on.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "kebab-case")]
        pub enum OnlineService { $($(#[$doc])* #[serde(rename = $id)] $variant,)* }

        impl OnlineService {
            pub const ALL: [Self; [$($id),*].len()] = [$(Self::$variant,)*];

            pub const fn id(self) -> &'static str {
                match self { $(Self::$variant => $id,)* }
            }
        }
    };
}

macro_rules! online_services {
    ($($key:ident $variant:ident $id:literal $name:literal $hosts:tt $url:literal $kind:ident $options:tt,)*) => {
        services! {
            /// doi.org, Crossref and DataCite: DOI lookups, DOI checks and retraction checks.
            Crossref "crossref",
            /// NCBI PubMed and PubMed Central: PMID and PMCID lookups.
            Pubmed "pubmed",
            /// arXiv: arXiv ID lookups.
            Arxiv "arxiv",
            /// Open Library: ISBN lookups.
            OpenLibrary "open-library",
            /// OpenAlex: title and text lookups.
            Openalex "openalex",
            /// Wikidata: item lookups by QID.
            Wikidata "wikidata",
            ClinicalTrials "clinical-trials",
            FederalRegister "federal-register",
            CourtListener "court-listener",
            /// Explicit catalogue searches only. Each prefix needs its own grant.
            $( $variant $id, )*
            /// The Internet Archive's Wayback Machine: snapshots of links.
            Wayback "wayback",
            /// The websites references link to: link checks.
            Websites "websites",
            /// Unpaywall: open-access status by DOI, with the email you give.
            Unpaywall "unpaywall",
            /// ORCID's public registry: names of a work's claimed authors.
            Orcid "orcid",
        }
    };
}
catalogue_table!(online_services);
