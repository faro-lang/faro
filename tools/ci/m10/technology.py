"""Conservative source checks supplement the full inventory pin and review."""
import json
import os
import re
import stat

from materialize import ROOT, digest, regular_bytes, require

ENGINE = "crates/faro_engine/src/"
SYNTAX = "crates/faro_syntax/src/"
CLI = "crates/faro_cli/src/"
ROOTS = (ENGINE, SYNTAX, CLI)
FACTS = ENGINE + "ddl_facts.rs"
PROFILE = ENGINE + "profiles/"
DDL = PROFILE + "postgres/ddl/"
RENDERER = DDL + "mod.rs"
NAMES = DDL + "names.rs"
STAGED = ENGINE + "candidate/operational/projections.rs"
PACKET = ENGINE + "query/packet/ddl.rs"
LIB = ENGINE + "lib.rs"

# Whole reviewed forms, including the alias and the local test imports.
IMPORTS = {
    FACTS: ["std::collections::BTreeSet"],
    PROFILE + "mod.rs": [],
    PROFILE + "postgres/mod.rs": [],
    NAMES: [
        "crate::catalog::manifest::sha256_hex", "crate::ddl_facts::NameCandidate",
        "std::collections::{BTreeMap,BTreeSet}", "super::{NameCandidate,allocate,bounded,claim}",
    ],
    RENDERER: [
        "crate::ddl_facts::{Column,ColumnReference,NameCandidate,Reference,Table}",
        "names::{allocate,bounded,make_fk_constraint_name}",
        "std::collections::{BTreeMap,BTreeSet}", "std::fmt::Writeas_",
        "types::{format_sql_default,physical}",
        "super::{NameCandidate,Table,allocate,"
        "make_fk_constraint_name,quote_ident,render_tables,}",
    ],
    DDL + "types.rs": ["super::quote_ident", "crate::ddl_facts::{BaseShape,DefaultValue,Shape}",
                       "std::fmt::Writeas_"],
}

MODULES = {
    PROFILE + "mod.rs": ["pub(crate) mod postgres;"],
    PROFILE + "postgres/mod.rs": ["pub(crate) mod ddl;"],
    NAMES: ["mod tests {"],
    RENDERER: ["mod names;", "mod types;", "mod tests {"],
}

ROUTES = {
    LIB: "mod profiles;",
    STAGED: "use crate::profiles::postgres::ddl::{RenderedTables, render_tables};",
    PACKET: "use crate::profiles::postgres::ddl::{Header, render_tables, script};",
}

# Include comments and inactive tests. Each approved digest binds the complete
# lines containing a match, in source order and with repetitions preserved.
DIALECT = re.compile(
    r"postgres|sqlite|mysql|sql[ _-]*server|kafka|rabbitmq|redis|mongodb|"
    r"\b(?:bigint|jsonb|bytea|timestamptz|octet_length|char_length|numeric|"
    r"create\s+table|alter\s+table|primary\s+key|foreign\s+key|not\s+null|"
    r"uuid|add\s+constraint|generated\s+(?:always|by\s+default)|"
    r"deferrable\s+initially|initially\s+deferred|"
    r"boolean|text|identity|references|default|check|unique)\b",
    re.IGNORECASE,
)
APPROVED = {
    ENGINE + "candidate/binding/k2.rs": (30, 'ab41df4deabb31b114589a520ce70398a166ad2bd90ae898855252e2c35ae73c'),
    ENGINE + "candidate/binding/k2/confirm.rs": (4, '199438f2720a69e8f82af93dff9cf41c2e1fd0decd580f011cff160468641786'),
    ENGINE + "candidate/binding/k2/flags.rs": (5, 'ce55d9a2933338cd8b0ff59163b4efa764703f5fa069bb060e6ede8a718b4dd5'),
    ENGINE + "candidate/binding/k2/tests.rs": (55, 'e215e1b83c0512a24eca2e24f0237d3db4803828ed0402fbcdef184671edf27d'),
    ENGINE + "candidate/binding/k2/tests/cases.rs": (367, '707ffa8a19ba365cff68945c302cd7111568cdfad1e9f9688ba6deeeea8304c8'),
    ENGINE + "candidate/binding/k2/written.rs": (50, '1d6b74d94578617ab892a27d3ce89cd4b7c5c7fa0f76a8d16cb1a516efb2bb66'),
    ENGINE + "candidate/inspection/column_values.rs": (18, 'a7be373d580cb8aa5ee526499afe24b20a929f970e1341c3426cb66e5e6c163c'),
    ENGINE + "candidate/inspection/operations.rs": (15, '6ac7bcdd9b5ca5c87bcab9ff6825b2e42c185804037734fe740f725751d723e8'),
    ENGINE + "candidate/inspection/operations/changes.rs": (9, '60ac38dff57d23ca731cae373c86e459449009994091ccddf50bce31efaf176d'),
    ENGINE + "candidate/inspection/operations/claims.rs": (2, '6ea6743ceab43382216c57dc8ffbbc18500db253ea18a01fbc090a1862932a73'),
    ENGINE + "candidate/inspection/operations/paths.rs": (46, '28e85f3c16a5eae8f18b68d205e00e9129350bd27c43334e2f47a82e0c60cd28'),
    ENGINE + "candidate/m10_tests/constructors.rs": (29, '2306468905acdc9d8d9827d6dbd3ad13b23ec66199eb6df13d38048336a0b935'),
    ENGINE + "candidate/m10_tests/driver/cases.rs": (91, '157d9e3d5534c921270beeb72920d761df4cbbb7d1a44c5afa45c3df12477799'),
    ENGINE + "candidate/m10_tests/driver/claims.rs": (93, 'ae9a6e284ad29870c2f0fd273a41df96702164a17a7450c1f6b8b0f99fa20d5c'),
    ENGINE + "candidate/m10_tests/driver/lifts.rs": (15, '228afaf3ba85ac60dbed272e5c516ccfb98156ea67140607021800364f17abf2'),
    ENGINE + "candidate/m10_tests/driver/mutants.rs": (11, '9276d7a9af561d26aaf0f4303132d275641c986b72f906489c5b31ce50b43b6a'),
    ENGINE + "candidate/m10_tests/driver/paths.rs": (39, '7176f8c889d8e04a951d339fb4bd34de49b6320d4e4dc345370e430c68e0c885'),
    ENGINE + "candidate/m10_tests/driver/records.rs": (61, '37b43a3dddd97dbb50c98c4845cca43b11ad9dbeaa2f0d3268912abba463983b'),
    ENGINE + "candidate/m10_tests/driver/refresh.rs": (60, '6cf38a6643764127c282ca2f64fadbf66c915cbdcac5afbed64eb77f4743bb06'),
    ENGINE + "candidate/m10_tests/driver/views.rs": (59, '1d1a94ace43c528e61c8a532e9e1640330d0dd1244e37db5d074ac596f6ed96b'),
    ENGINE + "candidate/operational/mutation.rs": (23, '1ffdc0ed6f420b563ea6eb2f261f3f4a73a3fd918d99daae459e2389348bff6c'),
    ENGINE + "candidate/operational/mutation/delta.rs": (11, '748db4c462ace7cb2384499e8d13660d901147327368e274ef72ab949bbb7411'),
    ENGINE + "candidate/operational/overrides.rs": (26, '9cb9205a30b92e17af12f2cc009fce379cb38eeb6058bd32c025e1fd11a11ff1'),
    ENGINE + "candidate/operational/replay.rs": (21, 'cbb774830063429b023173a2f348832a6ded9536f40caa01bbf425e3638b4693'),
    ENGINE + "check/e3/explore/operational/replay.rs": (12, '27d3ff89f9f0a20fe1f2e0c0b7beb97b9af042bef5f56e60b96af0c39c0896b7'),
    ENGINE + "check/e3/explore/operational/replay/hits.rs": (11, '55f4e0a28e9c3fbb89a94c5884b0cc07297a61c1a68f4a8c4749ae87704b77d6'),
    ENGINE + "check/e3/explore/operational/joins.rs": (1, 'c58a81585baf6c226f4779d30469570703212e0997d6f2df7a46e0aee7bb5888'),
    ENGINE + "check/e3/explore/operational/dispatch.rs": (7, 'f311eb96497eafe64301135ee6de24ffe4028742059598263b60f39808b6f061'),
    ENGINE + "check/e3/explore/operational/deferred.rs": (2, 'cf684c30bb00b5c1730e606844aa73796ffdc97a15d04e4f3bc2f4ab5514ee31'),
    ENGINE + "check/e3/explore/event_checks/joins.rs": (8, '002234f9b7e485dfdd4aaff9fe66f123caf4386f162804da936a952b5a11eae0'),
    ENGINE + "check/e3/explore/event_checks/effects.rs": (4, '24c4c5d6f5e63b1d9e85efad78691908331b48241eb94eb6a9653dbec7292143'),
    ENGINE + "check/e3/explore/event_checks/dispatch.rs": (6, '4478fc590fd18c5a6c93de7ad47f733b6d91914f58b95efc25af2f0c7645b414'),
    ENGINE + "check/e3/explore/effects/routing.rs": (2, '02e35dd3b422904c365c2232781b8e5018944de23993a06561eedc55f53b9533'),
    ENGINE + "check/e3/explore/effects/products.rs": (3, '297b8724674cd90e52ae2e2baf04ad89309e9454fa44dc52f64ac6ba9d95a53d'),
    ENGINE + "check/e3/explore/effects/obligations.rs": (5, 'dedcca4f91d9e7b7f8fe3c1709e8d8c134dc40dec779ab4b9694108817e6ce2f'),
    ENGINE + "candidate/operational/binding.rs": (9, 'd035e36c2079b9bb5db7f534934fe363596e74fcccc2ced64d6d52b9e6f34369'),
    ENGINE + "candidate/operational/binding/tests.rs": (83, 'd10f97d1141ca9970acfddea304f7c9e64a5d6ae93f32a9f1b15b56378d523f3'),
    ENGINE + "candidate/operational/effects.rs": (3, '043ea964237d71cf83596dce2c334d672a71a4671982716d8d398bff55f34a99'),
    ENGINE + "candidate/operational/effect_records.rs": (1, 'd36f1b72237118226956caf87cc44b360a2e14e6ec38c70078cbccc62efe91c3'),
    ENGINE + "candidate/operational/drivers.rs": (1, 'e860b3f69ca3cbdc380b19b68889165ab93ac937ce8c3d2ce4acfb1ba8f18116'),
    ENGINE + "candidate/operational/dispatch_inputs.rs": (10, '9bca6c4f72880a043270db703e6bd5639745468256c37670cfe9de0b96ca6baf'),
    ENGINE + "candidate/operational/broker.rs": (2, '4dbbcc73ef4f3376cf656a518a19033b709e87094a43d3c3eb09faaab6d7c06d'),
    ENGINE + "candidate/m10e_tests/transport.rs": (5, 'e7b4feb6c095bccd20a47cc9d9a37691079433b2c12bb660df37d5b01def6569'),
    ENGINE + "candidate/m10e_tests/sources/waves.rs": (2, 'bc960680ab97e70e1e734eef0cad7518dbe9bfc40c3ed2e9ee0cff0bfe2f2342'),
    ENGINE + "candidate/m10e_tests/sources/inputs.rs": (4, '7d44617e18509610439abc4c4776e17b480bf9ca650cb814c9ef094b53b2b9c1'),
    ENGINE + "candidate/m10e_tests/sources/failures.rs": (3, 'be332cc2829eae336b3dfeec190d215044e27376de09194c69f4e98484d8c759'),
    ENGINE + "candidate/m10e_tests/sources.rs": (4, '7a26d0978161f769d2493845f62a4255faf5562ce93d8aaaa888bf2f0e754438'),
    ENGINE + "candidate/m10e_tests/retries/handlers.rs": (1, '6c959c4af87ad9b40e962f3ad6e2a5408efa2fb24bb42e83c9eb4986f652c2da'),
    ENGINE + "candidate/m10e_tests/retries.rs": (1, '1dbd0d157cf29e8bf02c4fb70c73fd228eb913c936e18548edf6ef903819e616'),
    ENGINE + "candidate/m10e_tests/records.rs": (17, '139b7667b08aaaa5ac221ff1b21595ac6afe990545c6d094ad3be1950659f2b6'),
    ENGINE + "candidate/m10e_tests/obligations.rs": (2, '3d00e7d0243a7022db2013dcdd153e2c8471d4c5faa523efda5e1db1821d2eed'),
    ENGINE + "candidate/m10e_tests/legacy.rs": (10, '4205100c66631dbfee34d10c7a0c907c366319b4a11807da21f922b19e7e0667'),
    ENGINE + "candidate/m10e_tests/fixtures.rs": (465, '8f6196bd7ecb57797fa6aa2d84b3f413df05c70b2c7ad58f31b54aefa8d42e68'),
    ENGINE + "candidate/m10e_tests/fields.rs": (34, '5864aa175a808dc0464e2a1b26c95f2c0c34522d63c3ee69dbd28b78eff4bf90'),
    ENGINE + "candidate/m10e_tests/effects/terminals.rs": (2, '0bd44531362fa2af66e6276af40e54811cdc11b39fa125e9bcdbe375c0a2d9a1'),
    ENGINE + "candidate/m10e_tests/effects.rs": (8, 'b3eb6899f09bb6291bbb0161105121a33f9cb1d3b1a1d16fdded8594a389091c'),
    ENGINE + "candidate/m10e_tests/corruptions.rs": (45, '862a58bf14c455b6b84355ff1b0820f849b7869140c3c798d5278454858775b9'),
    ENGINE + "candidate/m10e_tests/consent.rs": (7, '7d2baa7db01d22df679afdf374bcc0eaa9d86dcd527e5e847a7ea3f7936f670c'),
    ENGINE + "candidate/m10e_tests/bounds.rs": (14, '0bd0ea052336555c34489f95c5f9b3de7a8fa7700895ba011b57e0dbfb982fb7'),
    ENGINE + "candidate/m10e_tests/accounting.rs": (8, '7747fe3e0b4f526343cef8fe880591ae0b80d472119c49f64536f048fe6c124f'),
    CLI + "cmd_bench.rs": (9, '2fca21cda2db0815c527df96c6fedced9d86f6bafdd434046f8552657f5678b7'),
    CLI + "cmd_core.rs": (12, '18bad2a17bc9dba0b6962ca784e59c55b54b389ff38d51a0af66d1075309a48c'),
    CLI + "cmd_diff.rs": (1, 'b2c3d4ae4c3d6f3a2bd2b9513cdfdcf69647518412868c9de4ae38234d1c7f63'),
    CLI + "cmd_guide.rs": (1, 'ad70f140fba13dedd691f63fd437610194a4fb2a652abc9f7005539ba488243a'),
    CLI + "cmd_proposal.rs": (1, '11c3aa0b7f7cc5337f94bac74d309f4da7319d0cf64d0b1267c6a821803de3dd'),
    CLI + "cmd_query.rs": (17, '71859a0c175e260f0d8cba6057f857066363bf0550b0c2a8c57b2f247aa6064c'),
    CLI + "cmd_render.rs": (2, '35473eb2ff2354466e63edde2cfe95f080f079e5c99dd40fd0b629be8af7be47'),
    CLI + "lib.rs": (43, '38199922dbad6a23783f7154339be94ede84ee1b26eabf35a73d0a55178bfaa5'),
    CLI + "lsp/mod.rs": (2, 'fda918f53f9fefe3630519c037d0101bf4e88d00ad4f6ef0d41a165c698b76b3'),
    CLI + "lsp/protocol.rs": (7, '792df3a5b8704f031bee633dd309d9f049402d09645c4b3bc55ba1ced848b69c'),
    CLI + "mcp/mod.rs": (3, '614909c15c11b2a25d74a493c9aebef237926018bf1d3aaf641e822e81658e72'),
    CLI + "mcp/parse.rs": (15, '59e6eb7300bd281340675830ca9ed7cfa12af6256633d5e4f0117292825b0ae2'),
    CLI + "mcp/schema.rs": (3, '4f56f875b520e580fde593081837cb4ef14e2c249ed322ba3a096b986df24a60'),
    ENGINE + "bindings/mod.rs": (7, '3cd753725119abd5982c99cee71d7f3537dd31ba79623bdd0c5c643115feda71'),
    ENGINE + "bindings/validate.rs": (1, 'c8296cd8c1807b4a2e52704548be8f0a03fb95996355168050a808e909d89888'),
    ENGINE + "bindings/yaml.rs": (27, '20c254b85cb6caef292430f4d93ef3dbff26688c9e7e6faf4f40bc49644f005d'),
    ENGINE + "candidate/activation.rs": (3, '77f503e69f3ce04f28f684639f3087924815b8a6116db3c4daa9da13badf5e85'),
    ENGINE + "candidate/binding.rs": (24, '8dadeecff6f0421cc7ba95f7dddf63f7d4b8cf517f22768b9611c3783181bd69'),
    ENGINE + "candidate/binding_evidence.rs": (29, '980900fa79aedc4331ad5d03d606c3b3ad2457287a61fdf0705ed1ba2c8f9f90'),
    ENGINE + "candidate/binding_tests.rs": (128, 'bb4cb65cd70f0af677ff18109a31eb105e22267215482a7bf057988eb913508f'),
    ENGINE + "candidate/budget.rs": (14, '0aff0aa99ffefdd2d3ad6869632352a5a7f2b42bed766ed74c4592fb179743d9'),
    ENGINE + "candidate/calls.rs": (15, 'd9b121a6260403bd8099570294d3e058f9585d8699c1728ce0f5f04157d6c4cd'),
    ENGINE + "candidate/calls/bounds.rs": (3, 'c18a4790c15a9005e30501d18848bb87a5d0aee8204b6269e176ac26574f01bf'),
    ENGINE + "candidate/calls/domains.rs": (7, '817a4ac1f7313ba65a7c4d3b40355ab19da84cd06baf6ae68bdbb09095d42bc0'),
    ENGINE + "candidate/calls/static_checks.rs": (17, '5678cd98b22ce43286b75d797995909804a4f6cc3ba319402bc37056c4ee0726'),
    ENGINE + "candidate/calls/types.rs": (18, 'cb1e434dd679dfba4b1cb98230d9b29ed3968fda86a76d0b020af225443dda6a'),
    ENGINE + "candidate/claims.rs": (5, '2f7a5435847594f70b0cc53abe76dc700283a855ca0fb10ded968260426927fa'),
    ENGINE + "candidate/consent.rs": (8, '46cbd9ed7c2ea361e792960090f131ecaedf05da7db60286af6713e9ea9cd14e'),
    ENGINE + "candidate/contexts_evidence.rs": (6, '968c56d80b2b56767b0d952e30ebf54f03e7c14bb2a42a4c2ac1e22a72bb6afa'),
    ENGINE + "candidate/contexts_evidence/actors.rs": (4, 'ffc2350f590ac7519cf18fefd155baa5d2e0aed246e1af5f9581b6bf38239fb9'),
    ENGINE + "candidate/contexts_evidence/fields.rs": (3, '35bcaea9c17d7eb7beb61bbca2a63f85f0c49f9b941af6b9e1448e96de3a3fcf'),
    ENGINE + "candidate/core.rs": (8, 'e519fbb2ddd3d893e7d3267a245b4753c2fa4e30f78d104a3619304c0c5fe011'),
    ENGINE + "candidate/core/edges.rs": (5, '2fb5bcfb6d4b30bf36757529a33034dfc6ec8964a826510b0d2589eae09270a9'),
    ENGINE + "candidate/core/flows.rs": (5, 'd158df0c840680020fc172aebfd7785176a119e13758e0a2348a6521599dd09b'),
    ENGINE + "candidate/core/lock_depth.rs": (7, '321790f0ce882d405ec1f89eacc6701a643f97b96672ccf69f4515d01a4d13af'),
    ENGINE + "candidate/cycles.rs": (1, '695839e1e3cddb181508292e1e222be9b94358abed27e971162fcd4bcb2236fb'),
    ENGINE + "candidate/dependencies.rs": (12, '5c1207e8311338239163f1472f856ccc7410b0addbdab3ada8c6c16fe245dc5c'),
    ENGINE + "candidate/destination.rs": (21, '6bb2be09c79cda077abbcf9fc6679af8203f6d39d26ec6c68e3dad654e775d46'),
    ENGINE + "candidate/destination_tests.rs": (58, 'c79ff464b13a09e5d06c3f6e105c896f70e9531d2933b603b88e8b789cbcde14'),
    ENGINE + "candidate/destinations_evidence.rs": (3, '9578450ec115cf1752f2a76658eabb03e17505d3d259e4e967ddae2b8f374270'),
    ENGINE + "candidate/destinations_evidence/challenges.rs": (6, 'ddd25c3e285f1196ab53a2118f24d304b48ce1c4c0462781b233387e7afbf7db'),
    ENGINE + "candidate/destinations_evidence/constructors.rs": (8, '3153b118237cf23966b1eb02e527a06fa5c8ca29b29568e33b7a1e05055683d5'),
    ENGINE + "candidate/destinations_evidence/private.rs": (14, '68e0ddf44bf2fa7c27ad3d7dbf4cfd1f7f0461292bfa65f8d524059be9e5cfe5'),
    ENGINE + "candidate/destinations_evidence/products.rs": (5, 'd0d04e0cce143aeb5d22da58e68d8736dc1143bb0156391aa4e7bbb9a5973672'),
    ENGINE + "candidate/destinations_evidence/repairs.rs": (44, '6a9560ec3ec54b6ef7bf3c7249479e2dd09aff6c8e52530f38856d356c95f250'),
    ENGINE + "candidate/destinations_evidence/values.rs": (7, 'bb7a344febce27c715ba19bced723730dea87dc5762971ec6b7813b6592b00de'),
    ENGINE + "candidate/diagnostics.rs": (9, 'caec55708a63fdd536c2c4c8dbfe5230cdcf1ff14171f9bd44de0471cbf6f477'),
    ENGINE + "candidate/effective.rs": (21, '3cad6b792feae0cbfb98edb249363d3ba072aea9592f3231a435e2b6071e6895'),
    ENGINE + "candidate/evidence.rs": (17, '34add57d1569f86551ac59085b7483a348a3810a77f3c5d6cb6fbcbda8d5bae9'),
    ENGINE + "candidate/evidence/contracts.rs": (2, '1842461ac8dc61687eb5d1769a6ab63b1534e119581217d1ed5cd9ca980d47c3'),
    ENGINE + "candidate/evidence/input/history.rs": (14, '004b7f5788183da6edc91c2c7a1a9c6dc491afea908b29a668ef4dd0583952e3'),
    ENGINE + "candidate/evidence/input/history/outcome_tests.rs": (62, '97e4d52ebee55e301511d289f90ee29dd7eea84ef0c5792b64d0c0731f923f76'),
    ENGINE + "candidate/evidence/input/history/tests.rs": (124, 'ee90af5cf7db374357da9cf3d9a4ca0c74ef26509c1613c9e6eb961d4925c5b4'),
    ENGINE + "candidate/evidence/input.rs": (7, '64cecb84a7d2932c30e1a2fabe23ebe47f96d410c4eb864f99578c4b9e6a2b43'),
    ENGINE + "candidate/evidence/input/machines.rs": (1, 'bb13902edeee56f4fb711b8701564f632c2d43de1647e30f0db268f132aa1677'),
    ENGINE + "candidate/evidence/input/ports.rs": (3, '07f2b2fd439bfc164341e71ce2a39fcf3a1d7a03489714fd77d7922c61fa722c'),
    ENGINE + "candidate/evidence/input/predicates.rs": (6, 'a07f0baabd581be695075c48a949285ff36b7c0d6e2f71cbe7145cfa16b90c97'),
    ENGINE + "candidate/evidence/input/scope.rs": (5, '0f2ceedda2e1227e687e88ae02197193f8b1bbc75a24a0a4cbf2d062d2821a5d'),
    ENGINE + "candidate/evidence/runtime.rs": (9, '649f12dc5540dd6a5a1f2217622eb10912f7a86837bab1631780ca9daaea10d1'),
    ENGINE + "candidate/evidence/structural.rs": (4, '0f1bfedfac94501b7d8ee58bdd73444db6e02487a94a6c726e0e8f1f7fbfe2a1'),
    ENGINE + "candidate/expansion_evidence.rs": (7, '04a7cd9b13148374606b41f3cc1c7904ed6161d305cf1877ebf9cb97cc8de642'),
    ENGINE + "candidate/expansion_evidence/controls.rs": (14, 'b0872f77b914421276b9cc1c81c863e90c964ad76aceded393502166265ad4a5'),
    ENGINE + "candidate/expansion_evidence/failures.rs": (16, 'b44958e8e98e78310be573a00c7b7c64664e1c319a1c1a180f327e8435703ac4'),
    ENGINE + "candidate/expansion_evidence/links.rs": (12, 'ff71a5900910ea6dc00a1ddad0847345035a79b0044bbebb489523daec882f77'),
    ENGINE + "candidate/expansion_evidence/values.rs": (24, 'bdcdda17975640266f8c718e8e2519a6026381a6182d3c2ef4503bcf000b4a49'),
    ENGINE + "candidate/failure.rs": (20, 'cfc50c6331fe01eaf2255d07ecd373cd761bd2c2683adcf6eeec29f254ce0bae'),
    ENGINE + "candidate/graph.rs": (48, '15c666522eeef0ce7b7ae3ceb081bdd7738923a5bd3057366b84de7d9396fad2'),
    ENGINE + "candidate/headers.rs": (16, '78deb166804bf8266ec10f6085a5e93ac673c67acad490ee712dec8d55d035a0'),
    ENGINE + "candidate/identity.rs": (6, '006c29ae5635074c705a872474cbbd05d1bb1f129fa6769f6e4e2c13d64c74ce'),
    ENGINE + "candidate/identity_evidence.rs": (2, 'a395b8c25e27970a7b332e7a10188ad9c72c8bb9a027c165eadfef53ad887721'),
    ENGINE + "candidate/inspection.rs": (14, 'de1831dd53abddd318163812fd5e5f12b5541661038572e04b092e8a19d92e56'),
    ENGINE + "candidate/inspection/access.rs": (8, 'cd4ce694ca7a87107e8bf5b5d3fbb5f7265f4b9d4190c024f512a5c9e3693853'),
    ENGINE + "candidate/inspection/api.rs": (35, 'b00e65491af443436e7cd650cb0bfdda16f81c840dc0c700d402f131d0e7d7dc'),
    ENGINE + "candidate/inspection/diagnostics.rs": (7, 'a9d48d3553c903e7668af7eea83ef2212e28284cd67dc71002a18adbe7add556'),
    ENGINE + "candidate/inspection/proof.rs": (21, 'c18849c036b7fe3350c4621a59dda8171dfa2cf2c7a624498c42f7061a6237e5'),
    ENGINE + "candidate/inspection/settings.rs": (16, '2d030e048019a952b627a9aae16f28aff6d8d8afeaa525e5f1b4a7eebede792c'),
    ENGINE + "candidate/inspection/tests.rs": (16, '0fcb7feb4a6078a06c577a7526912b02564d52fa3ef0fc32ff4601d545043a91'),
    ENGINE + "candidate/library.rs": (6, '408e1acba5c16a5c65b7c6b3d6e5340926ead04d6f9a3188bd67b7b571a2bb64'),
    ENGINE + "candidate/m10_tests.rs": (8, '9ec023daae8e34c14f0b85708812bb227aa634cc78d2800294c99ded4470cf4e'),
    ENGINE + "candidate/m10_tests/contexts.rs": (1, '4ccc48cbef3805be773eccc652a0995b99b114c21296ca4695a36e6e76f0c273'),
    ENGINE + "candidate/m10_tests/contrasts.rs": (60, 'e329093e166086aa65a894868b628ba11cf219db13d749e0c80a5107d4ee2924'),
    ENGINE + "candidate/m10_tests/driver.rs": (19, '42edf714e00b774854f363d20bbc5906271e9ed7037f00459325b91de32963ec'),
    ENGINE + "candidate/m10_tests/machines.rs": (2, 'be2395eb5d2c8d1aa3e67ccadf5d395d033612f1bb3155ebd4efec4f53ebef25'),
    ENGINE + "candidate/m10_tests/projections.rs": (25, '9e1cfeb99b240b195ad1b189175f5bf1e37d07ebb732cbe33950226b2a2953ec'),
    ENGINE + "candidate/m10c_tests.rs": (33, 'e31e296cd94eb2fca53edfd827ee1e5265f81fb831843760fe6e8219a3b487bf'),
    ENGINE + "candidate/m10c_tests/checkout.rs": (45, '08f0172f344edfa962609d871dad88680606ba9c0cd37f6b962ba00b3e8f8689'),
    ENGINE + "candidate/m10c_tests/fixtures.rs": (81, '2755774a89059b1cdb100be3332b18ca6cf3887b6b3f383506a350baa5369ce2'),
    ENGINE + "candidate/m10c_tests/limits.rs": (9, '4e4c2de6efdddb44aa6bfab4f55e805726f7c72dfe26110aa88938553a938f4c'),
    ENGINE + "candidate/m10c_tests/protocol.rs": (48, 'bc0cd15a359dd39bff25136d3f361912ebea50556871e17cb5d9403d350d65a3'),
    ENGINE + "candidate/m10c_tests/records.rs": (40, 'bdcca1f936e0a687d9131800c9be3314b20cd6e7ccca98a09909b8c98fa4d5ed'),
    ENGINE + "candidate/m10d_tests/accounting.rs": (20, 'c18da56fa98d08dc7fcda64d97de440247114910098e9a4bb6dab2c21c7196f2'),
    ENGINE + "candidate/m10d_tests/actors.rs": (3, '43f1d86fd12b8a36973b47420462d546883b677629c9f1133884d1e6fff3f2a5'),
    ENGINE + "candidate/m10d_tests/bounds.rs": (13, '4491484bcfbb08c03acef021c4e1fdc91aac277fc9eaa07aa9f2f480ae26fc98'),
    ENGINE + "candidate/m10d_tests/bounds/probes.rs": (3, 'cad920333900e5a47bc9a55a10fb19e66184f06a3f450a07baec1b34be9d3b16'),
    ENGINE + "candidate/m10d_tests/controls.rs": (7, '53b906474564c76b3f195d020345af5fd6acc330c4ad6cced645ad6dad052cab'),
    ENGINE + "candidate/m10d_tests/controls/dispatch.rs": (1, '9a205b3bac8fe2ae5cac8133ffdbd8e5bf2604dc1cc95d697769731d39c7cd8b'),
    ENGINE + "candidate/m10d_tests/controls/generated.rs": (2, '1a83211a86c3ece40bd0f125dfabf64e57f2af7b6bdc27bd0816991f7c132dc5'),
    ENGINE + "candidate/m10d_tests/events.rs": (5, '8cc8e88acbe0df21b9487ed5cf810fa875d7fad09c3332b68fdf9da6db2d1dbe'),
    ENGINE + "candidate/m10d_tests/fixtures.rs": (209, '4239ebe4b4bbd21f4b3bd8da30f8e8190e19aad76e9e8f25be26ee299a9740ce'),
    ENGINE + "candidate/m10d_tests/locks.rs": (6, '28580770cdbd55cce280a89982730bab9969e036162d500eb3902d9cdb2cb38c'),
    ENGINE + "candidate/m10d_tests/records.rs": (11, 'c29b30c1219c3366137c8a2f54f507318a6ac3a82fe66a41fd3f7007ed5ad2c4'),
    ENGINE + "candidate/m10d_tests/records/identity.rs": (6, '0b1737d32c43f5d5de217cd15b4557d165d15d792550d337c4a838bdf1775435'),
    ENGINE + "candidate/m10d_tests/reentrancy.rs": (15, 'c52d7d55d905a1271b77d93ed282512952fdd8d21fb8fc28ae846188981dc22a'),
    ENGINE + "candidate/m10d_tests/replay.rs": (8, 'caba471ff56b3226d4d6df6698461c391e8b9babfe8b1b1edb7cbe9bd2096e8b'),
    ENGINE + "candidate/m10d_tests/transactions.rs": (5, 'b269af845b0569a0b5a6f2b076e76a76f2b092905ffd31c7c9301c5022c5474a'),
    ENGINE + "candidate/m10d_tests/transactions/commit.rs": (4, 'df6fbcaf8c9a558f99a1bdd11485f39b81da13ed8b9c7a1ca58c248172228713'),
    ENGINE + "candidate/mod.rs": (6, '8997f386c6be1a2f02aaeb6eec1b95dc2e867ae1f6eaae974698bdf9e67d98b6'),
    ENGINE + "candidate/operational.rs": (17, '32a8f3245f6303ab147b3baaab0289144d96fb9a27e0d2b7b55272f57c695c68'),
    ENGINE + "candidate/operational/actors.rs": (8, 'f1b6eccf431767dc9fad2a849aac334dcab7b03fd753007c01c53d32876ae4d2'),
    ENGINE + "candidate/operational/admission.rs": (4, 'add846f2faa6a9116f1d8e1536dd629552c64208e1d138b43fcf487d33bd4d31'),
    ENGINE + "candidate/operational/dependencies.rs": (9, 'dcb723a6375dea893540ff0066ffa71f60058d393f0a3df98e8633849687a616'),
    ENGINE + "candidate/operational/events.rs": (58, '733807ef9fafb381cd365dbe82da32a41ccc4c80aa0c7985f632cac8fbe7971a'),
    ENGINE + "candidate/operational/exits.rs": (5, '4f95ec5d6be3bbc0bb96aed8f8491baab7dedeb6365dbdda9ef2dc02ad7964de'),
    ENGINE + "candidate/operational/interfaces.rs": (4, '7be3b91cdeef6b80c6bd03961de42aee9908ff8b9a0f5c0673e3ea4bb81dec19'),
    ENGINE + "candidate/operational/invocation.rs": (10, '57d45758a7218b2f61a54e29daec65443c29e41a91a2228dd7b2dcd3051419c3'),
    ENGINE + "candidate/operational/limits.rs": (10, '48b52f387ae5846517f111f3e333b0dd1c962cc7c608b7d71caf68cc28623f0b'),
    ENGINE + "candidate/operational/partition.rs": (25, '1cc55c2bf494ffbf1b406ef4e48d6f33e8e2c782a5709b24f6662e52ec62cc50'),
    ENGINE + "candidate/operational/paths.rs": (13, 'd8ff8db9915a39120c370883aa1576b6362df09a4ecc21c54c3b548d4231c3a8'),
    ENGINE + "candidate/operational/paths/groups.rs": (7, 'b77d2157a19a58d44e8fcd5c16130870a591f8416765dece6bc7ecd44d678691'),
    ENGINE + "candidate/operational/paths/rejected.rs": (3, 'a0a98c84da9911968c0d207389062e2230f94e6307c6ee963241b1bbc1eeb936'),
    ENGINE + "candidate/operational/projections.rs": (45, '5e912e022630550e9fe5ee15c9387880adf18f540a8ef0fa7ab61fe75eaedf81'),
    ENGINE + "candidate/operational/properties.rs": (5, '072f334320c9b20fd56cbe266daac0479c59f08e1477455a0c52e0b57f7cb637'),
    ENGINE + "candidate/operational/regions.rs": (7, 'e920008f7cabc75ba6070d92bb7b3e3b728c57704ac35373b45432e84446b7d3'),
    ENGINE + "candidate/operational/relational.rs": (17, 'eeabc30986eef95ebdf3bdbb613f732179976aff90d1a5bd17208f802ed0edda'),
    ENGINE + "candidate/operational/report.rs": (29, 'a9339e37ded8f71c162c3c3998149583db339234ed58e73a7f6df43783bde5bc'),
    ENGINE + "candidate/operational/seed_checks.rs": (4, '930d3be50e9c739bb308f4efdda3098a68230e5e0ff99a120b6f0a354277fb2a'),
    ENGINE + "candidate/operational/terms.rs": (2, '4a816e7b351ceab5146bcc94966f0adacad104f11b15ac74841f0c188cf3f0b3'),
    ENGINE + "candidate/operational/values.rs": (31, 'bc6ca222d6eb5314604b0b2793dc43a99abc9bdd3ac999a61a96b843a4611563'),
    ENGINE + "candidate/origins.rs": (7, '0b057325a5e7b344b39fd40aae038a4da67601d5c722ed4bf0a5549dbb2779d2'),
    ENGINE + "candidate/parameters.rs": (16, '9ffb034cf5fe7f70ab5ac1089a6e53e8aefa45cbc2383e420a3509ec909794ac'),
    ENGINE + "candidate/preflight_evidence.rs": (21, 'e8956c84a03ec6239f25aaad4aafc4d02de613a3f07e0a90f7ecc3c66a4daeea'),
    ENGINE + "candidate/products.rs": (4, 'b0cac1091d8817356dddf9d714228909a9b611a8f8f963618f6b8fc7662eb1d4'),
    ENGINE + "candidate/products/contracts.rs": (7, '150e3858ce53d614010e8997ff3a7b5d3dd9fbead408498e364c282213a0ea97'),
    ENGINE + "candidate/projections.rs": (3, '3b4b89615fb4100d194f19b81820e8cab9fefd3cdee55b5504bcdd4f50754d9b'),
    ENGINE + "candidate/proof_evidence.rs": (21, '05c862f0b2b7e409f884858f6c8699d49a086addb6f431b6b1a4fd03b67a2afb'),
    ENGINE + "candidate/proof_evidence/corrections.rs": (20, 'cd9db70009ead540f2e6e7a3461ca6841f692ea0230916b97be9a040b2733306'),
    ENGINE + "candidate/properties.rs": (7, '31368348706b75f114172f639fedfb86cf5fd8e178ba7b6a1254dceb1d1138f1'),
    ENGINE + "candidate/receivers.rs": (16, '93b4d5eb3c74dc292ead047bba9d0222d56a280e01e6ff166b98d4f60bbfc786'),
    ENGINE + "candidate/recovery.rs": (5, '0eb5da315247c07d62c076412c9cd21fcc30400372b114f335a17f7cf1895d58'),
    ENGINE + "candidate/references.rs": (14, 'c8ac3d3a8785e0f85955153338904951545fda731556ff4dbb3c562635585535'),
    ENGINE + "candidate/refresh.rs": (8, 'fd7b362da25770b5959809fdbea7dc0f0836452158c3edb3ecc938185d5ccae5'),
    ENGINE + "candidate/refresh/cases.rs": (8, 'f6de1f58150c7ff59a1c1a47fef4c8bf180fda6e564343d26b73c9c505e1a238'),
    ENGINE + "candidate/refresh/impact.rs": (6, '965b2a9404e3fefb7c6014ce42d3671c66769417bf715f4b39a3569787dd250c'),
    ENGINE + "candidate/refresh/model.rs": (8, '5ad2544c9b24ade2f10854343e0e8e84a6aa9c4c6138ad608809176709414f23'),
    ENGINE + "candidate/refresh/policy.rs": (16, '0528696979e2cc6aea2689d862037f597a899cb6247fb9cad47955b2d2363a61'),
    ENGINE + "candidate/refresh/tests.rs": (27, '79cf68e25f3c8140be5dc6855fdf43335c0356f21ad98bf21c190aafce4dc529'),
    ENGINE + "candidate/refresh/verification.rs": (8, 'ebf5bc6abdda82afb2d4c09c0f1a25066f23e2c3a908b1009fdbe4805c44564e'),
    ENGINE + "candidate/regressions.rs": (97, '1d598a47d31c7ca768703ed6add02f5f650a5e9f26278c2b0f0d07eeb82354b0'),
    ENGINE + "candidate/routes.rs": (12, 'f7c3a11f3946fa9be49f9e7a9b9a40e26ebf61c6e952cd6af785ac98de69b82a'),
    ENGINE + "candidate/scope_evidence.rs": (1, '9d519269a4bb9c78276002171969bcfe46ad4a4e17acc8453f864e952b3613d7'),
    ENGINE + "candidate/selectors.rs": (25, '3d29b87ab8c6ef9cb41a098313a8092ead6487411cdde79980cbc5d23fd9a266'),
    ENGINE + "candidate/signatures.rs": (18, 'e11eb513d37d48af755f8cb09b46ff5050cca849ae123118b87b57773259b0a2'),
    ENGINE + "candidate/snapshot_evidence.rs": (14, 'f5007b88c07872afef5f285e4f1684240d486715a19f82c407cc1cce13cad0e3'),
    ENGINE + "candidate/static_tests.rs": (12, '717af57aea99dfdaa6274a6ff11c60bf13c97e7c232f49845f44336b91aa71c4'),
    ENGINE + "candidate/substitute.rs": (38, '9b71ed0e4165fbfa5142649313dcc2ddd3d55bd965b671e7cf2e01b8c2156669'),
    ENGINE + "candidate/view_tests.rs": (23, '7df1fd8eced9cc15279e165b872629963876345512b2e672fcfc8bc63e69d877'),
    ENGINE + "candidate/view_tests/chains.rs": (19, '023594afaccf96767408868ec8d5b182f6d59c52919364ef7fc22fe1094ff275'),
    ENGINE + "candidate/view_tests/proofs.rs": (3, '5429ac3c04eecc47c5f99881dbfad4ac1cdb19a4a75ee213d5d36c777f1209ed'),
    ENGINE + "catalog/mod.rs": (49, '2d84d31871117c64c485ff63ba60a3ffb9b3d7093814b3c2dba7fe7f3d8a9c90'),
    ENGINE + "catalog/overlay.rs": (9, 'e11d606c1ff26ba7ea6890b9b1d26f6e3c3f752c6e10a51ac7ba9929ebd5e69f'),
    ENGINE + "catalog/snapshot.rs": (26, '55ae98a3332e965f45ecd050be49bd314e81174a05afa90cbe2b493102e65375'),
    ENGINE + "catalog/versions.rs": (24, '75ed5e8ba1034e25f056987efc096cdfb10855784fabee73a7489a43b835de7c'),
    ENGINE + "check/e0_resolve/collect.rs": (3, '7120adf2bb10c370c0c1c58d02ac90427ccddd66b9d4d17b2d5b45617a9bf32a'),
    ENGINE + "check/e0_resolve/flows.rs": (4, '1577b553c8f4c292aad68b63775d0b09e6d6f07eadcf9b7d8749b464e319e368'),
    ENGINE + "check/e0_resolve/flows_cfg.rs": (1, '13e920691939a62369689e4935aa57f49eaf551626b6e8ccf967ec8d604b4729'),
    ENGINE + "check/e0_resolve/mod.rs": (5, 'a2668eb82a67a8a4a7a72d41184c07a2e165deda0223a7da99ac234fb6681b1d'),
    ENGINE + "check/e0_resolve/ports.rs": (14, '10e64d1d360fb6e539e779d83151d483e71c4dd9355841688a90df81fed913da'),
    ENGINE + "check/e0_resolve/relaxations.rs": (2, '180473dc9185c3cf6fcf5dfb3422302296d37857cd8b367c057da6a1f08ba515'),
    ENGINE + "check/e0_resolve/visibility.rs": (19, '9a1782c0059c0ef26bf1810b296608d93df90a6586c4c4584ea9baf277556022'),
    ENGINE + "check/e0_resolve/visibility_comp.rs": (3, 'c637dc09776e2afbac33325a84857052c7d62d5028763596f422cfb12d6c6d25'),
    ENGINE + "check/e0_resolve/visibility_helpers.rs": (3, '1563eb1e13c99fa7f0a6c11dfd70b0c2399bb4779cc212ecb295efadf60ac065'),
    ENGINE + "check/e1_graph.rs": (7, '23f1dff06bfa569ff71575854500b21f4990ac8883d5351e93f2ec2f5ff13ef3'),
    ENGINE + "check/e2_interval/checked.rs": (4, '383c9df5501459d4422d9050ea7b932e7b447ff3b7b3a1d9eb85e3c03d7667f5'),
    ENGINE + "check/e2_interval/eval.rs": (29, '9bc4cf51ea5230cc5cf37ca3425ff27f0f78bb4f63eed5cc6003c744bb6c957e'),
    ENGINE + "check/e2_interval/flows.rs": (7, 'f9c6e5fab2e63cfc50b249423d79a1bc791386f38f86b3403c1822be2eb195a5'),
    ENGINE + "check/e2_interval/mod.rs": (27, '4824cb1772250b565c00557b0d8375d35cc87fe36f805825242745cfc1395715'),
    ENGINE + "check/e2_interval/ports.rs": (3, '9b24d701a0167452ccaacbffce22049f336e1b4c82e1109f62b8793a96749408'),
    ENGINE + "check/e2_interval/refine.rs": (3, '884d6046ddd20ac520e04b4d702b7905cae5ea5062a88921e8e1ce04a409cffe'),
    ENGINE + "check/e2_interval/requires.rs": (6, '8f050f97f020d4843c993d1696c7506447d0d61ba1883a85d1ef2c00bf2cf40b'),
    ENGINE + "check/e2_smt/assignment.rs": (1, 'aa88f048c5ce14ec5489eefe43814745dd8b0694d1076273f038c3f0bba58a2b'),
    ENGINE + "check/e2_smt/encode.rs": (1, 'ffffd38bfacb883e77eee6a10a3c119327e3f1f12e4d54d6e0cf9a4af7c8f3ec'),
    ENGINE + "check/e2_smt/mod.rs": (12, 'd04e2cbd63a01c1d82b42afd46a1d8deaaa4883ffc26c6f86ebeb00ff081219c'),
    ENGINE + "check/e2_smt/paths.rs": (14, '031c155232047e64f5b74cbe2bb3dc0760980f7747cda8a751544dc6cb905867'),
    ENGINE + "check/e3/explore/actor.rs": (2, 'e2e3b840bfc8bc82141a7cbd0122f68d820f500324ba31dc4a7cdc4af32b02b4'),
    ENGINE + "check/e3/explore/actor_locks.rs": (1, 'f6e7bf08abcfd02116466fa753003df17ec79f8985d224bc5f556282e4ef4bb4'),
    ENGINE + "check/e3/explore/actor_outcomes.rs": (6, '292e2f605f2bb04a180c36571efe6a4e064c998f61ebb89473b95c07bb710f82'),
    ENGINE + "check/e3/explore/actor_outcomes_env.rs": (2, '2d4636d7b8699fc8e1070c0f28a0c1ee03b9f2129c1e0d1dd9b9fdfc1d7192bd'),
    ENGINE + "check/e3/explore/actor_tx.rs": (2, '16886bdd5a6ea204f8e3a2887d3b83c3e5c1e2d4b391c6dd544ad8e1a28d78e1'),
    ENGINE + "check/e3/explore/actor_tx_iso.rs": (2, 'a4beb7db8e96acfcd6f3923acb243dbcf7cf294064fcad58e224cbb01333f798'),
    ENGINE + "check/e3/explore/attempts.rs": (4, '56acf7d1c9ab6040a4519865172dffab13b1e6ef11715208a41cc877d9ffdc00'),
    ENGINE + "check/e3/explore/audit.rs": (12, '8a168aa2e17134a5e25eed11e69d68ed8769e0c745d78e07fb9928059a3807d0'),
    ENGINE + "check/e3/explore/eval_pred.rs": (2, '5b7e31f8828b7bce8a83b986fbb2ac4196734aae922e2ca990eb7834546c9187'),
    ENGINE + "check/e3/explore/event_checks.rs": (14, '029b7258b9010fef4fc48c9defa5a301e8f98ccc9c4d326b9e80c095eceed7d8'),
    ENGINE + "check/e3/explore/event_checks/admission.rs": (5, 'e82658630c4af9e9d08cb491d59a2d6f1e7b45ae8bde010734dde0d62d1deaed'),
    ENGINE + "check/e3/explore/event_checks/call.rs": (10, '937952e1fc96c9e5329cb76d874b5f6a2e4cbe9a85dc8d773ced3a96c09f2df3'),
    ENGINE + "check/e3/explore/event_checks/triggers.rs": (6, '75020e43e46c739e956c5add0688cabf9f26d328b5bcf9ad17957f8aa16c9dd2'),
    ENGINE + "check/e3/explore/feasibility.rs": (11, '34df4082d149c26102f758d3e10a254f672a49c4627575c4d42a313aa572a1a7'),
    ENGINE + "check/e3/explore/invariants.rs": (3, 'fe675600642eec29d88ec52c85bfcde2c101eac387cce19722468b0533b57f5d'),
    ENGINE + "check/e3/explore/joint.rs": (1, '7f0f52882c5c17d37e5c566f83966c5d208053d4bcb738c769ef79ed4c0d9d8e'),
    ENGINE + "check/e3/explore/mod.rs": (5, '13cdfeba3136ed16ee066c9d38eaf58380f4f4c17b1991ee285790ada7159755'),
    ENGINE + "check/e3/explore/operational.rs": (6, 'af127d2afb3394d5fbad2bc12fc5c32a17048479d031c90c14faf7d059546503'),
    ENGINE + "check/e3/explore/operational/edges.rs": (20, '94d2dce027617e6f195dc375de9f9d7bab1340db3c2185e8be9d0d3613d44804'),
    ENGINE + "check/e3/explore/operational/reads.rs": (3, '5b8d5d8d86d301e817c0c2e4f50fdcc427dcf58cfc105117d05d976cbc5289b4'),
    ENGINE + "check/e3/explore/operational/roots.rs": (4, '1ff5d72924042d5a9315a09678f1cdc223f437479ce5804544a2c40a2de7e7f2'),
    ENGINE + "check/e3/explore/policies.rs": (5, 'f6ab202a0ce7625951f6a931b70aa2f7bfd58f6ee7e14783ced81a1ea3e9de12'),
    ENGINE + "check/e3/explore/scenarios.rs": (3, '3395c80cbfec1240b17f2a40947182fa4f10d4312d0099582a2cfbbba8ddfbe9'),
    ENGINE + "check/e3/explore/search.rs": (2, 'b9fc471923cec99c1f6ae0a00628f726c653340900053290358e2da5c89e00af'),
    ENGINE + "check/e3/explore/sources.rs": (2, '6d95a063a67e5a6057740d215e44b910f407065c12216b55af9f5da506ca607d'),
    ENGINE + "check/e3/explore/sources_redeliver.rs": (2, '309c50a3d58378793f96bb873e747f8ff38893811be527661fb881eacbacb032'),
    ENGINE + "check/e3/explore/trace_scenarios.rs": (3, '79b6bbe1d1556502ac618ad1394f36d68cdec29cad97d7bf409a21eca8b76512'),
    ENGINE + "check/e3/explore/trace_snapshot.rs": (2, '4951f64bee2c9a70d76ae33bc9d5ce14bf30bb0eff754cf01e3e44897634d0a7'),
    ENGINE + "check/e3/explore/waits.rs": (2, '260f3f2e81bd77ce1af509971a087bf5f37d48866047b8f1af5be3da127919aa'),
    ENGINE + "check/e3/mod.rs": (7, '92375a02001e31b1bc4a807e30c61063149fce4db7f97e4915355520b3a3affd'),
    ENGINE + "check/e3/model/checked.rs": (4, '83a01cc0b1a2c01ba22c7c19a98be4cfb1888c8748f1ffb273f5ead39a274943'),
    ENGINE + "check/e3/model/contracts.rs": (4, '646ca2fc7321a0837e6670b5146a74b7c0e04368d66f341834d080255d2d0d2f'),
    ENGINE + "check/e3/model/flows.rs": (4, 'a2a1544ca34f1e800efa9ceedf57e7e9d980c678b95f095783a9fb1f59faf8c4'),
    ENGINE + "check/e3/model/helpers.rs": (13, 'c39f35e9490033ed1d861b7614ed01efc85913dd20ac4753e71a55887a238114'),
    ENGINE + "check/e3/model/mod.rs": (18, 'fcee860ad5c41a6eed45c8f00033adc0c69982f3390f72d9611c9b2aee6b6b35'),
    ENGINE + "check/e3/model/operational.rs": (3, 'fe92571cda94266a21d941eb1ad8db58d6fc943429b132076b8edded3632a710'),
    ENGINE + "check/e3/model/pred.rs": (1, '18075425e53e0ac13938194f5b588e660c4929faac1f691de6e07816f56fc5d1'),
    ENGINE + "check/e3/model/primitives.rs": (3, 'd1bc2a9805cc0364c46dfd04d050f0c4015578bc17b58aa7a55c91b0229e0622'),
    ENGINE + "check/e3/model/primitives_ports.rs": (4, '36a528ee850224c357e1666eafa68114b2bec44ab8a8b46a8eb8b840a0e6ce9a'),
    ENGINE + "check/e3/model/sources.rs": (2, '6b99dcd7d5268cad7b01543467e9cf1519fc1f37c74888d9edd2ba1a1d3b0278'),
    ENGINE + "check/e3/parallel_tests.rs": (24, '525c683aadcf8efbfd3b1721c498e8b5b5b44ab3c88ced58d827bda728951a7f'),
    ENGINE + "check/e3/vacuity.rs": (4, '0bf97d53f386bdb4c57abdd97508c5cbacb912d0b0c8a4b2e8fc532e16bd6f38'),
    ENGINE + "check/smt_solver.rs": (7, '7132768fa673398109577d13f9e784568e7c38bd494911f72f26fe9b03422348'),
    ENGINE + "check/smt_solver/staged.rs": (5, '42cfc7911a515596ca99b1e8725d8c3315a70e56232a6987111a16fc83ac4a45'),
    ENGINE + "check/smt_solver/staged/frame.rs": (4, '67713330df6417d8a5437f777aa959af08f044a302429f3a0a6818f90dbd1b64'),
    ENGINE + "conformance/eval.rs": (14, 'a98540ebce0fa27b209e8950427536699a32428ba222057a92f3d482eed5852e'),
    ENGINE + "conformance/eval_flow.rs": (2, 'dcc8c33e7f96146e08a46902245d959ab17b695937441d1d4658126894966173'),
    ENGINE + "conformance/facts.rs": (5, '33fdf1694aa0ae02bf790331c8012cda1c976c95ffe3a04101642d4035157b90'),
    ENGINE + "conformance/mod.rs": (5, 'bb2b9a06b9e27181182a11fb5334c20cb6d1d517049714d0282e802a4fbb50b8'),
    ENGINE + "ddl_facts.rs": (16, 'c6df5267f9c20405d8a0d5e58fac6c15a4bd1d457120d58f8060fa3baff946df'),
    ENGINE + "expand/macro_validate.rs": (2, 'a808b2a87822cd3084cc45c6ec465bc401513d58293e4487d54bb4fbf5f20247'),
    ENGINE + "expand/macros.rs": (2, 'eab0907206b084dd72ed1283d646b0ad480dfcf0dcd60a3e099e889bafe4614d'),
    ENGINE + "expand/macros_bus.rs": (1, 'c209e670349ab315181342ff2d189e759da3569d54abf7f48af1a857815988bd'),
    ENGINE + "expand/mod.rs": (2, '9988b3bda793eba8b27edfa73f92f06f982d63449a8ad0a943a1a62b57f73bfb'),
    ENGINE + "ide/completion/members.rs": (7, '580b087f806f5d363e795c94c9cb948b3baf871632d676ff46179061f1f101a9'),
    ENGINE + "ide/completion/mod.rs": (12, '9eb24e607a8a7466757ef9179a71d656b4c25e053e2671e25760cfd3add18184'),
    ENGINE + "ide/completion/scan.rs": (10, 'a79a127534bf014fb144bd7b2db5c3199a0f77246faebd35b80197bd44f8568b'),
    ENGINE + "ide/hover.rs": (23, 'a46316608f9cb2c75ddaf3dc0f901972048d94742e91c8d763adb3c690a8fdd8'),
    ENGINE + "ide/mod.rs": (6, 'd587d28a02c6750ea0accc32e2561f3df9fc5ad6efde3d46bc6782579116f9aa'),
    ENGINE + "ide/navigation.rs": (20, '51db5a09ee56b56d38ca255a9acbf379e26ecd1c56cfe725ab0a766529e867c6'),
    ENGINE + "ide/semantic_tokens.rs": (16, '956869728a9b6baaa7e47147041d9e0df000e163786bf6fad4175720d271552e'),
    ENGINE + "ide/workspace.rs": (40, '91f05c46494d94750833cdb87b6147a76f0174b83dc2318f8a5cff29761d6415'),
    ENGINE + "json.rs": (1, '0e98dd80fa2e6ef0116c29b1f41e4e4c29b0ff4e61f6ccba4a7a05687b5973ec'),
    ENGINE + "lib.rs": (9, '3e49d8d34bec5902703c36d7101b28d338e26fcb91a251da4844d7e8d97bda72'),
    ENGINE + "parallel.rs": (4, '3c676c2abb316896c22a5bd3a7c111ab342183426c361b0dbf3221118e29ebe4'),
    ENGINE + "parallel/observer.rs": (12, '246364269f1eda95bdc4f85d320f47965ffe36024739188596a317a0294ab5a9'),
    ENGINE + "parallel/probe.rs": (13, '8d32082a519c039d1c78c7d398ef5e78008de3c83647d1511f1c35ad550f09c6'),
    ENGINE + "parallel/probe/work.rs": (27, 'b9353830251e6094fe8b1c22fae6a40a54c72fc2e104809af304f9b77b0b348d'),
    ENGINE + "parallel/subprocess.rs": (8, '11eea527750dc9abe4e385ef771dcb8551947ab8f8ee932ff0c55970c5742f7c'),
    ENGINE + "parallel/tests.rs": (12, '4c4d0b2a6bf40512dfff472e3a7d1ad3ac23dc43419038b48148e26bcc1e86a2'),
    ENGINE + "query/diff/compare.rs": (3, '5be7069119c1c482053ade9b64c32fc34ed83d78486dc5337fe6a8f1d80b8beb'),
    ENGINE + "query/diff/mod.rs": (10, 'db9ede1d494c9d592414abc1fd90631e0d2d9745f6b6e89b314b5f810a5bb42c'),
    ENGINE + "query/diff/render.rs": (1, 'f45c7b8de166d20e403926dc5e76547aa1ed6ba542766c4c46b8db695b672647'),
    ENGINE + "query/guide/content.rs": (9, 'fa471f0f0cf8d4e5fc81a8c849e3256c3aac4cc60f5650618048fe650b125064'),
    ENGINE + "query/guide/mod.rs": (5, 'f12096960ac13102f01f380ffcdeda88824686206b919cd73ec8d350464727c4'),
    ENGINE + "query/mod.rs": (6, 'd934bef7bf07dd7dc53d1ccbc252a85c6a97835efca920e6bfd9657f6b94ef14'),
    ENGINE + "query/packet/bindings.rs": (4, '67ecba6af3fc9fe5a4c29513be5c4a94f2e2f630370c76ed28b1e0a52f833c4c'),
    ENGINE + "query/packet/blueprint.rs": (5, '11cf6a81949e0b480b880bc929eab622fbcc16c0a130b3836076fb5e33934698'),
    ENGINE + "query/packet/checklist.rs": (6, 'a8be08ff770dfdaaae515f7a8f1be0131777260bd650ff589bf22770970d21cb'),
    ENGINE + "query/packet/ddl.rs": (50, 'fc9d46b631e28ee61748e19d681b3ffdfa4d54c7a7828be9ddda61fdbbea53f2'),
    ENGINE + "query/packet/ddl_types.rs": (48, '3549dfee714f6c6c2b908116d230644d6475b9914af02ee175a7f42571243bc9'),
    ENGINE + "query/packet/helpers.rs": (3, '61e1e3a855c75273db5dcd7d885424827024c7eec7ac7db39fbafd9ec8f5a422'),
    ENGINE + "query/packet/mod.rs": (18, '378a7c0d98b3589cc91f2a738bb778d111c6a321f6db3fae61eab0f6b5172e83'),
    ENGINE + "query/packet/render.rs": (6, '76f0fd8118a58c0d2313a2ee7560a0a7a558c8941f6014442b04c3656494cdec'),
    ENGINE + "query/packet/scenarios.rs": (7, 'a622cd7ba7de7b6f11171137dd552139b0141f65e2b75921641609f0a2be4ab6'),
    ENGINE + "query/packet/subject.rs": (20, 'a223f040afff67409c73a217d732d8f527cb84880cfda83d89a9d076aeffc064'),
    ENGINE + "query/packet/work_package.rs": (2, 'facc9a520eafe9cfdf862d29333d364bd27fc01584f7b6f997d5da0b12a428a7'),
    ENGINE + "query/packet/work_package_members.rs": (1, '929b40f08d0789b2bbd199774e7aa6ec3b3f42a1e898776c51170268821fd756'),
    ENGINE + "query/patch/add.rs": (27, '86f28ef21cf73b5f302703ebb58c570f23e1af807414e8c5659c1fd3dc2b9381'),
    ENGINE + "query/patch/add_like.rs": (2, '2235fdbd4ecbbd2211b4363ca2a647aad445fe6f55b73af17b965d0a8eda62e1'),
    ENGINE + "query/patch/del.rs": (1, 'cc8dd274418f8bda15817052e26c6d9848089c5ca68e2334953ad34053cd4407'),
    ENGINE + "query/patch/helpers.rs": (8, '33b5d34049afc699ac4d5e81594887aba79dc5626d058872c8f58bb25acc1771'),
    ENGINE + "query/patch/mod.rs": (2, '411164f5006ef816437c2cba1716dd8f8fa63aab83bb0bcbdb1f213dd862b4b4'),
    ENGINE + "query/patch/resolve.rs": (1, 'a1f62ae52ec5c5713ccc6cbce6334cb762f08995ddc53b13455647ac2bb1dc81'),
    ENGINE + "query/patch/set_port.rs": (8, '79f558fc28d9af2cc0191ee77bbfb90337c4e16275227d8f5a6c43e4ba74d739'),
    ENGINE + "query/patch/set_step.rs": (7, 'a00d418fcccec3f080e501761aa4c60164bc18538f3d950280fa3a2ffec705e4'),
    ENGINE + "query/patch/set_top.rs": (37, '5d464754622e9e96a33fe521da4137dd04dbf007961c806574461e0640a31920'),
    ENGINE + "query/pool/mod.rs": (9, '092461603a0184451f4c37f2ec23cf4dfbd444326f0d112082f16207b3f7e33c'),
    ENGINE + "query/propose/decide.rs": (6, 'dda3582830d4607c25aebce3f40b6bab947ef04cf49b4c8a4e55c29c14fc153a'),
    ENGINE + "query/propose/diff.rs": (7, '8cbd05a01b7ad706601386611698d78c0a2f43956ed7704fbceb2d1f32db2abe'),
    ENGINE + "query/propose/mod.rs": (12, 'e617d7fdda8a099598efb7b131baa9d2fab393c7760b72ee00e88d167122837b'),
    ENGINE + "query/propose/save_what_if.rs": (1, '637bd104dcea20c6002c482fc93963658b0d96ac0a3aae18aed91b862ad83384'),
    ENGINE + "query/propose/workflow.rs": (5, '1f6ee56549adfd7ab5ceb713413fa0d79fb4ae800f500ac7652977978137b7de'),
    ENGINE + "query/refs/mod.rs": (2, '53bbb7ac46a1c176240b796ef72453cd09ef532ef1fd337b9818bcda5d29b992'),
    ENGINE + "query/refs/walk_decls.rs": (1, '40a7ea4dd66cea3e75072cca6cf888dafe71edc684658827e86f684b7c693d12'),
    ENGINE + "query/refs/walk_exprs.rs": (6, '714d7c98ce2196bb06d98524dc69c2039cf74dcfeead3787b9ad20ee6b089fcf'),
    ENGINE + "query/render/extract.rs": (11, 'c97fa16e9e711347357cc7ab661afae4677510e1f2126a2fed954079b488d7a3'),
    ENGINE + "query/render/extract_banner.rs": (4, '6a5a9358d9a1fe5ed70aaf18060f44362d0ced66c230bbea49e26368ceda9ce3'),
    ENGINE + "query/render/extract_cex.rs": (11, 'e142d8d3a78c3cd0732e9a9ecfc8bf55cd3753ec159a67ab5a5ffec78c6e578b'),
    ENGINE + "query/render/extract_contracts.rs": (5, '29bbf0fc10165e569c078d76ab520544ddfa30e4d7c3664a7c122e9df6075cab'),
    ENGINE + "query/render/extract_flows.rs": (3, '8fe76de57c8396a778d5eac3962fc1ce65ef763d53462592d37ac69219f4a1eb'),
    ENGINE + "query/render/extract_lifelines.rs": (2, '368972eb632a8fd1ed00c18da3f261f3f642b2fca55d000a8c5308fe194f61ed'),
    ENGINE + "query/render/extract_machines.rs": (3, 'b5d665edb242a672d37ef92ca1051183cbabb945599a5c24ea20703de0028b1d'),
    ENGINE + "query/render/extract_sanitize.rs": (3, '34a25cc9b9f7a0ce307551f8eda91cfc76aa9d31a72f3137a3c35ad0c7c93cbe'),
    ENGINE + "query/render/extract_scope.rs": (4, '0129cbb726aa88eb9f372ff8d8c743b4f041a2754d4eb43edcf07568f82d60f9'),
    ENGINE + "query/render/extract_scope_diag.rs": (1, '011effe05d29c00fe298d71a1003a9e2f6cbe65e7b18d88229e99379e666f222'),
    ENGINE + "query/render/extract_topology.rs": (1, '011effe05d29c00fe298d71a1003a9e2f6cbe65e7b18d88229e99379e666f222'),
    ENGINE + "query/render/html.rs": (2, '5cc523992481cc3340a391bef122b1c6a5f73c628bbb4772954c021afcf54166'),
    ENGINE + "query/render/html_sections.rs": (1, 'dad882afb15ec439149e285cf461603660269fbb2c8229840ac7657976c7abc4'),
    ENGINE + "query/render/mod.rs": (10, '82b12bc873bfeff0ce3b5b7ac602edda4341fc4f13fe9fc90545754e8fdb0e31'),
    ENGINE + "query/render/model.rs": (16, '13a4ffbbb07f829c45d06a804f0c87f3838bcbcc7c37a0b654206c8586e7e80a'),
    ENGINE + "query/render/svg.rs": (10, 'fbab4eba183867c060e76c23a5338c7ff6af163b5dfaed34bff36877a336b2f4'),
    ENGINE + "query/render_shared/html_assets.rs": (20, '6bcbd0c46c3971917f3dd27f509ceec7ddc9abffdec5bd521f37eb329ea99e6f'),
    ENGINE + "query/scoped.rs": (6, '2947c462d276c941d6072c25a58e5fb1c11c565a353814f36636025e1bbda6f2'),
    ENGINE + "query/sensitivity/exercised.rs": (2, 'f017735253b7865a19b86ab566bb0749adffc2fdd153dd19cabccf5af6b8fc95'),
    ENGINE + "query/sensitivity/mod.rs": (2, '7998c773c03c3a3a39756db078a9a39825a599f3b1f3b68de25138cf81364c8f'),
    ENGINE + "query/sensitivity/sanitize.rs": (1, 'c8296cd8c1807b4a2e52704548be8f0a03fb95996355168050a808e909d89888'),
    ENGINE + "query/sensitivity/sites.rs": (2, 'f017735253b7865a19b86ab566bb0749adffc2fdd153dd19cabccf5af6b8fc95'),
    ENGINE + "query/session.rs": (8, '66d82a3421531e00c4b3dd12f4c8b8e067cde4c83ead50c01ba5985009083b30'),
    ENGINE + "query/slice/graph.rs": (3, 'a280ea5ec8f8868a91d2d541b3f7a0f2acb336584c66994756d2051e8f59bda0'),
    ENGINE + "query/slice/graph_members.rs": (1, '011effe05d29c00fe298d71a1003a9e2f6cbe65e7b18d88229e99379e666f222'),
    ENGINE + "query/slice/index.rs": (3, 'a289930d72d88dde868ab1f2e0bcd3db40625f5b940fc6515b8646a765c30d3f'),
    ENGINE + "query/slice/mod.rs": (6, 'b2b22eed80c9df7c1de23cc8da62ae479c52fd20bb04bccbc0ad414a96439645'),
    ENGINE + "query/slice/query.rs": (12, '94502e065ce9dd83207c38ff7d722991937832ee5e794493bfcdb6d053c5f75f'),
    ENGINE + "query/slice/render.rs": (2, 'bad105de52a9ae9f2765135a1d8cf2e065309f55110f953cb147eb88dcdc1f8b'),
    ENGINE + "query/slice/resolve.rs": (3, 'ad3932ebe7bc30b5a7489eead88b74d14b7304eef089cd3fed95390ba57de748'),
    ENGINE + "query/what_if/assumptions.rs": (4, 'dc8b15fe989cfdc16c9013adf1745bf854a8cd89466f77c064193a77f07ee8d4'),
    ENGINE + "query/what_if/core_extract.rs": (7, '61f77bd909201e907aade17b12b8ad47b5f48d08dc26dde4ddcb3a030da65fa4'),
    ENGINE + "query/what_if/core_extract_checks.rs": (1, 'f84eee89c6fe8347f34a64edc6dec6f1ce294dc9868fee6314fbf5b27e852fdf'),
    ENGINE + "query/what_if/core_vis.rs": (1, '011effe05d29c00fe298d71a1003a9e2f6cbe65e7b18d88229e99379e666f222'),
    ENGINE + "query/what_if/eval.rs": (9, '04d5c64098a92fa70833d0683c1fdac6c957f27fa71fceb1c4b1c44ea9ce8699'),
    ENGINE + "query/what_if/eval_sanitize.rs": (2, '3af52f67c2d9c4afdb5590a4f8e82cf54575a7e044975589d515bca3903786da'),
    ENGINE + "query/what_if/lift.rs": (3, 'c49718d14015297158600a43a6dd446d61fa3bfdf7e4ac6dbacb82901b7511ae'),
    ENGINE + "query/what_if/lift_add.rs": (7, '9792e903df53a8895a036d73aef539930c66c8d718dd2bd3dbc8df2e17df1a5c'),
    ENGINE + "query/what_if/mod.rs": (19, '36f40b978b8e7e504d0de2bd104be599d09f909db5819b6c59baadd6e8f9e4fe'),
    ENGINE + "query/what_if/parallel_tests.rs": (15, 'bd00ce5eb4aecc2f955979cb69f6bc7d08d88fb874c2682a5f13e8acdba6e8c7'),
    ENGINE + "query/what_if/repairs.rs": (3, 'c1f08ef6205ad8f8f4d8b8341e74639213db6c54f026669d755bd7eb383d776d'),
    ENGINE + "query/what_if/repairs_types.rs": (25, '935e7162f5ecb52d9f28f5046ba0c48482dd74e1673cf4c9717fe3f62976b316'),
    SYNTAX + "diag.rs": (3, '6f2591ccfef92eb248b9e370d4c635a782ad7205859e4d5a913b444da5617729'),
    SYNTAX + "fmt/authored.rs": (52, '97e29de05577ed8591dcc63908dfb5201a73bed76584681c1abca6e06b81b488'),
    SYNTAX + "fmt/decls.rs": (8, '2d80e316559c2313d1a6992baf0f41b38637a3846e1231d7e8e55e60d50b8c91'),
    SYNTAX + "fmt/mod.rs": (8, '74d29d871aaa5c40acedb6702d6c84c3d5ebc444f539038721268a92dda4a2e9'),
    SYNTAX + "syntax/ast.rs": (8, '53198d268e982fe292cc9410619ff7f5a23fdd2978345d15cb505c1d448c7fe4'),
    SYNTAX + "syntax/authored.rs": (11, '05ee05c156507774b00a9a43a5f27690a6b5b1013422dec6fabda54f262f140f'),
    SYNTAX + "syntax/expr.rs": (10, 'ec59157478397e6aa9780a28b5171ddc4152e1c170bac3663d95c5ad8f41d09f'),
    SYNTAX + "syntax/lexer.rs": (12, 'deea83fc8037b9c3163eaf8bd413f05166fbe03b7ab981ff51c266db616a7410'),
    SYNTAX + "syntax/opline.rs": (5, '2a208bb139a4bff880c7a8b86968c28d31dbeea8b053a298c54ec4c8ac2bc15b'),
    SYNTAX + "syntax/parser/decls.rs": (2, 'c83b35a5b5a0d7117effd9007ad90eddb8281ed296a91d507c32c57fab761586'),
    SYNTAX + "syntax/parser/mod.rs": (17, 'b80052133b6a742bb49251ec34eeb1c3a97a28980709feffc40afb7a5e7cf829'),
    SYNTAX + "syntax/parser/policy.rs": (12, 'c1bafc6ddebce214bf8caf83b0273f2c71190b279757563b08cdb0dadd5fcc73'),
    SYNTAX + "syntax/parser/schemas_types.rs": (4, '3e764b6a6a55ca38eba8bbbd2c7bcb2b59d4a21d85f2cec843985aa77e07020e'),
    SYNTAX + "syntax/parser/settings.rs": (3, '3cc2c18bc6f3d5c24c60e4a012d7eed92ce676d54a2b9a05e5fcc9e9b036fd4b'),
    SYNTAX + "syntax/policy_op.rs": (6, '11e01566be0f13b8960c8001bc687038e4cbba3146986f33240629ab54c3be34'),
    SYNTAX + "syntax/token.rs": (2, '641b8c0c53c3aefdcee0670e62ae03cc6d09e86d8a48bce58fe6b16e95c07146'),
}


def fingerprint(source):
    lines = [line for line in source.splitlines() if DIALECT.search(line)]
    return (len(lines), digest(json.dumps(lines).encode())) if lines else None


def rust(path):
    return path.startswith(ROOTS) and path.endswith(".rs")


def walk():
    paths = set()
    for root in ROOTS:
        start = ROOT / root
        require(stat.S_ISDIR(start.lstat().st_mode), f"directory: {root}")
        for folder, dirs, names in os.walk(start, onerror=raise_error):
            for name in dirs + names:
                path = os.path.join(folder, name)
                rel = os.path.relpath(path, ROOT)
                mode = os.lstat(path).st_mode
                if name in dirs:
                    require(stat.S_ISDIR(mode), f"directory: {rel}")
                elif rust(rel):
                    require(stat.S_ISREG(mode), f"regular: {rel}")
                    paths.add(rel)
    return paths


def raise_error(error):
    raise error


def check_trivia(path, source):
    """Boundary files use only full-line Rust documentation comments.

    Never strip text. A comment marker may be inside a literal followed by
    executable code, even across lines. Reject ambiguous markers rather than
    guessing at Rust tokenization. Scan the doc comments for paths too.
    """
    for line in source.split("\n"):
        rest = re.sub(r"^[ \t]*//(?:!|/(?!/))", "", line)
        require("/*" not in rest and "*/" not in rest and "//" not in rest,
                f"trivia: {path}")


def dependencies(path, source):
    require(path in IMPORTS, f"module: {path}")
    require(not re.search(r"\b(?:path\s*=|include(?:_bytes|_str)?\s*!)", source),
            f"include: {path}")
    declarations = re.findall(r"(?m)^[^\n]*\bmod\s+\w+\s*[;{]", source)
    require(declarations == MODULES.get(path, []) and
            not re.search(r"\bpub\s+(?:use|mod|fn|struct|enum)\b", source),
            f"visibility: {path}")
    uses = re.findall(r"\buse\s+([^;]+);", source)
    require(not re.search(r"\bpub\s*\([^)]*\)\s*use\b", source) and
            [re.sub(r"\s+", "", item) for item in uses] == IMPORTS[path],
            f"imports: {path}")
    # Once reviewed imports are removed, only local types and primitive
    # conversions may introduce paths. Include absolute, grouped and multiline
    # paths, raw identifiers and paths inside macros in the same check.
    body = re.sub(r"\buse\s+[^;]+;", "", source)
    body = re.sub(r"\s*::\s*", "::", body).replace("r#", "")
    roots = set(re.findall(r"(\w+)::", body))
    allowed = {"clippy"}
    if path == FACTS:
        allowed |= {"BaseShape", "Self"}
    if path == NAMES:
        allowed |= {"BTreeMap", "BTreeSet", "String", "collect", "A"}
    if path == RENDERER:
        allowed |= {"String", "BTreeMap", "BTreeSet", "RenderedTables",
                    "ColumnReference", "types", "DefaultError", "super", "collect", "A"}
        body = body.replace("super::BTreeSet::new()", "")
    if path == DDL + "types.rs":
        allowed |= {"BaseShape", "Shape", "Physical", "DefaultValue", "Vec", "i128", "i64",
                    "DefaultError", "String", "u32"}
    require(roots <= allowed and not re.search(
        r"\b(?:super|crate|self|std|core|alloc)\s*::|\bextern\b|\b(?:env|option_env|print|println|eprint|eprintln|dbg)\s*!",
        body), f"dependency: {path}")


def check(files: dict[str, bytes]) -> None:
    paths = walk()
    difference = paths ^ set(files)
    if difference:
        raise ValueError(f"inventory: {min(difference)}")
    for path in sorted(paths, key=lambda p: (p not in IMPORTS, p)):
        source = files[path].decode()
        if path in ROUTES or path in IMPORTS:
            check_trivia(path, source)
        if path in IMPORTS or path.startswith(PROFILE):
            dependencies(path, source)
            if path != FACTS:
                continue
        if path == LIB:
            require(not re.search(r"\bpath\s*=", source), f"include: {path}")
            require(source.splitlines().count("mod ddl_facts;") == 1 and
                    not re.search(r"\bpub[^;{}]*\bmod\s+(?:profiles|ddl_facts)\b", source),
                    f"visibility: {path}")
        if path in (STAGED, PACKET):
            require(not re.search(r"\bpub(?:\s*\([^)]*\))?\s+use\s+[^;]*"
                                  r"\b(?:render_tables|script|Header|RenderedTables)\b", source),
                    f"route: {path}")
        route = ROUTES.get(path)
        matches = [line for line in source.splitlines() if re.search(r"\bprofiles\b", line)]
        require(matches == ([route] if route else []) and
                not re.search(r"\bpub(?:\s*\([^)]*\))?\s+use\s+crate::profiles\b", source),
                f"route: {path}")
        require(fingerprint(source) == APPROVED.get(path), f"dialect: {path}")


def self_test(hashes):
    """Run on real authenticated bytes, then mutate only private copies."""
    files = {path: regular_bytes(ROOT / path) for path in hashes if rust(path)}
    for path, data in files.items():
        require(digest(data) == hashes[path], f"authentication: {path}")
    check(files)
    rejected = []

    def probe(name, rule, path, data):
        changed = files.copy()
        if data is None:
            del changed[path]
        else:
            changed[path] = data
        try:
            check(changed)
        except ValueError as error:
            require(str(error) == f"{rule}: {path}", f"{name}: {error}")
            rejected.append([name, rule, path])
        else:
            raise ValueError(f"accepted {name}: {path}")

    e3 = ENGINE + "check/e3/model/mod.rs"
    probe("missing", "inventory", e3, None)
    probe("extra", "inventory", SYNTAX + "extra.rs", b"")
    for name, rule, path, addition in [
        ("alias", "route", e3, "use crate::profiles as p;"),
        ("group", "route", e3, "use crate::{\n profiles::postgres as p};"),
        ("absolute", "route", e3, "::faro_engine::profiles::postgres::ddl::script();"),
        ("syntax", "dialect", SYNTAX + "lib.rs", 'const DB:&str="SQLite";'),
        ("identity", "dialect", ENGINE + "candidate/calls.rs", '"BIGINT GENERATED ALWAYS AS IDENTITY"'),
        ("dispatch", "dialect", CLI + "lib.rs", '"postgres" => emit(),'),
        ("duplicate", "dialect", STAGED, 'CREATE TABLE "c" ('),
        ("default-fragment", "dialect", STAGED, '" DEFAULT {sql_def}"'),
        ("constraint", "dialect", STAGED, '"ADD CONSTRAINT"'),
        ("default-identity", "dialect", STAGED, '"generated by default as identity"'),
        ("lower-uuid", "dialect", STAGED, '"uuid"'),
        ("lower-boolean", "dialect", STAGED, '"boolean"'),
        ("lower-text", "dialect", STAGED, '"text"'),
        ("lower-unique", "dialect", STAGED, '" unique ({})"'),
        ("lower-check", "dialect", STAGED, '" check ({})"'),
        ("lower-references", "dialect", STAGED, '" references {} ({})"'),
        ("lower-identity", "dialect", STAGED, '"identity"'),
        ("mixed-default", "dialect", STAGED, '" DeFaULt "'),
        ("url-path", "trivia", RENDERER, 'let _ = ("file://", std::process::id());'),
        ("block-string", "trivia", RENDERER, 'let _ = ("/*", std::process::id(), "*/");'),
        ("raw-string", "trivia", FACTS, 'let _ = (r#"\n//"#, std::process::id());'),
        ("redis-type", "dialect", CLI + "lib.rs", 'struct RedisCommand;'),
        ("redis-call", "dialect", CLI + "lib.rs", 'redis_publish();'),
        ("redis-setting", "dialect", CLI + "lib.rs", 'let redis_cluster = true;'),
        ("process-block", "trivia", RENDERER, "std /*reason*/ :: process /*reason*/ :: exit(1);"),
        ("process-line", "trivia", RENDERER, "std // reason\n :: process // reason\n :: exit(1);"),
        ("catalog-block", "trivia", FACTS, "type Input = crate /*context*/ ::Catalog;"),
        ("catalog-line", "trivia", FACTS, "type Input = crate // context\n ::Catalog;"),
        ("include-block", "trivia", RENDERER, 'include_str /*reason*/ !("extra.rs");'),
        ("include-line", "trivia", RENDERER, 'include_bytes // reason\n !("extra.rs");'),
        ("path-block", "trivia", FACTS, '#[path /*reason*/ = "extra.rs"] mod extra;'),
        ("path-line", "trivia", RENDERER, '#[path // reason\n = "extra.rs"] mod extra;'),
        ("commented-export", "trivia", PACKET, "pub /*reason*/ use render_tables as leak;"),
        ("line-export", "trivia", STAGED, "pub // reason\n use RenderedTables as leak;"),
        ("names-resolver", "imports", NAMES, "use crate::check::e0_resolve as resolver;"),
        ("names-process", "dependency", NAMES, "::std::process::exit(1);"),
        ("names-override", "include", NAMES, '#[path="extra.rs"] mod extra;'),
        ("resolver", "imports", RENDERER, "use crate::check::e0_resolve as resolver;"),
        ("query", "imports", RENDERER, "use crate::{query::packet};"),
        ("solver", "dependency", DDL + "types.rs", "crate :: check::e2_smt::solver();"),
        ("process", "dependency", RENDERER, "::std::process::exit(1);"),
        ("facts", "imports", FACTS, "use super::candidate::Scope;"),
        ("path", "include", FACTS, '#[path="extra.rs"] mod extra;'),
        ("include", "include", RENDERER, 'include!("extra.rs");'),
    ]:
        probe(name, rule, path, files[path] + b"\n" + addition.encode())
    probe("reexport", "route", PACKET, files[PACKET] + b"\npub use render_tables as leak;")
    probe("public-child", "visibility", PROFILE + "mod.rs",
          files[PROFILE + "mod.rs"].replace(b"pub(crate)", b"pub"))
    for module in (b"profiles", b"ddl_facts"):
        decl = b"mod " + module + b";"
        probe("lib-path-" + module.decode(), "include", LIB,
              files[LIB].replace(decl, b'#[path = "extra.rs"]\n' + decl))
        probe("lib-path-comment-" + module.decode(), "trivia", LIB,
              files[LIB].replace(decl, b'#[path /*reason*/ = "extra.rs"]\n' + decl))
        probe("visibility-" + module.decode(), "visibility", LIB,
              files[LIB].replace(decl, b"pub " + decl))

    return {"inventory": sorted(files), "approved": sorted(APPROVED), "rejected": rejected}
