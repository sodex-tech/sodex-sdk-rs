// Published SoDEX Wealth Vault contract interfaces used by this SDK.
interface IWealthVault {
    function getAsset() external view returns (address);
    function getMinDepositAmount() external view returns (uint256);
    function getMinRedeemShares() external view returns (uint256);
    function getNextDepositRequestId() external view returns (uint256);
    function getUserDepositIds(address user) external view returns (uint256[] memory);
    function balanceOf(address account) external view returns (uint256);
    function name() external view returns (string memory);
    function eip712Domain() external view returns (bytes1 fields, string memory name, string memory version, uint256 chainId, address verifyingContract, bytes32 salt, uint256[] memory extensions);
    function DOMAIN_SEPARATOR() external view returns (bytes32);
    function nonces(address owner) external view returns (uint256);
    function requestDeposit(uint256 assets, address receiver, bytes32 builderFeeData, bytes32 referral) external;
    function requestRedeem(uint256 shares, address receiver, bytes32 builderFeeData, bytes32 referral) external;
    function claimDeposit(address receiver, uint256 requestId) external;
    function claimRedeem(address receiver, uint256 requestId) external;
    function claimDelayedRedeem(address receiver, uint256 requestId) external;
    function requestDepositOnBehalf(address onBehalf, uint256 assets, uint256 deadline, bytes calldata permitSignature, bytes calldata requestSignature, bytes32 referral) external;
    function requestRedeemOnBehalf(address onBehalf, uint256 shares, uint256 deadline, bytes32 referral, bytes calldata signature) external;
}

interface IWealthAsset {
    function approve(address spender, uint256 amount) external returns (bool);
    function name() external view returns (string memory);
    function eip712Domain() external view returns (bytes1 fields, string memory name, string memory version, uint256 chainId, address verifyingContract, bytes32 salt, uint256[] memory extensions);
    function DOMAIN_SEPARATOR() external view returns (bytes32);
    function nonces(address owner) external view returns (uint256);
}
